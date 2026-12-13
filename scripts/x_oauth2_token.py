#!/usr/bin/env python3
# -*- coding: utf-8 -*-
"""Lấy access token + refresh token X API v2 (OAuth 2.0 PKCE) và ghi vào secrets.env.

Bối cảnh Bean (M37 — social account registry):
- Sổ tài khoản social trỏ token qua TÊN BIẾN (vd `BEAN_SOCIAL_X_61E09975_TOKEN`);
  giá trị nằm trong `data.dir/secrets.env`.
- Resolver token của bean đọc lại secrets.env MỖI LẦN publish (closure trong
  `crates/bean/src/chat.rs` build_registry) ⇒ ghi token xong KHÔNG cần restart.
- Token X OAuth 2.0 hết hạn sau ~2 giờ (expires_in=7200): dùng `--refresh` để
  gia hạn bằng refresh token đã lưu (cần scope `offline.access`).

Cách dùng (tương tác — client_secret không bao giờ in ra terminal):
    python3 scripts/x_oauth2_token.py                 # luồng PKCE đầy đủ
    python3 scripts/x_oauth2_token.py --refresh       # gia hạn bằng refresh token
    python3 scripts/x_oauth2_token.py --self-test     # tự kiểm tra, không gọi mạng

An toàn:
- Ghi atomic (tmp 0600 + fsync + rename cùng thư mục) và khoá file
  `secrets.env.lock` — cùng cơ chế fd-lock của `bean-settings`
  (`crates/bean-settings/src/store.rs`), không đua với bean đang chạy.
- Token chỉ được ghi vào file, không in ra stdout/log; script không nhận secret
  qua argv (argv bị shell history ghi lại).
"""

from __future__ import annotations

import argparse
import base64
import fcntl
import getpass
import hashlib
import json
import os
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

AUTHORIZE_URL = "https://x.com/i/oauth2/authorize"
TOKEN_URL = "https://api.x.com/2/oauth2/token"
SCOPES = "tweet.read tweet.write users.read offline.access"
DEFAULT_REDIRECT = "https://example.com/callback"
DEFAULT_SECRETS = "~/.bean/secrets.env"
DEFAULT_TOKEN_SLOT = "BEAN_SOCIAL_X_61E09975_TOKEN"

RFC7636_VERIFIER = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"
RFC7636_CHALLENGE = "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"


def b64url(data: bytes) -> str:
    return base64.urlsafe_b64encode(data).rstrip(b"=").decode("ascii")


def pkce_challenge(verifier: str) -> str:
    return b64url(hashlib.sha256(verifier.encode("ascii")).digest())


def pkce_pair() -> tuple[str, str]:
    """Verifier 86 ký tự (không padding) + challenge S256."""
    verifier = b64url(os.urandom(64))
    return verifier, pkce_challenge(verifier)


def _validate_value(name: str, value: str) -> None:
    if not value:
        sys.exit(f"lỗi: giá trị cho {name} rỗng")
    if any(char.isprintable() is False for char in value):
        sys.exit(f"lỗi: giá trị cho {name} chứa ký tự điều khiển")


def secrets_update(path: Path, updates: dict[str, str]) -> dict[str, list[str]]:
    """Ghi atomic nhiều slot vào secrets.env, giữ nguyên comment/dòng khác.

    Trả về {"created": [...], "updated": [...]} — chỉ TÊN slot, không giá trị.
    """
    for name, value in updates.items():
        _validate_value(name, value)
    parent = path.parent
    parent.mkdir(parents=True, exist_ok=True)
    os.chmod(parent, 0o700)
    lock_path = path.with_suffix(".env.lock")
    lock_fd = os.open(lock_path, os.O_RDWR | os.O_CREAT, 0o600)
    try:
        fcntl.flock(lock_fd, fcntl.LOCK_EX)
        try:
            raw = path.read_text(encoding="utf-8") if path.exists() else ""
            lines = raw.splitlines()
            created: list[str] = []
            updated: list[str] = []
            for name, value in updates.items():
                target = f"{name}={value}"
                for index, line in enumerate(lines):
                    existing = line.split("=", 1)[0].strip() if "=" in line else None
                    if existing == name:
                        lines[index] = target
                        updated.append(name)
                        break
                else:
                    lines.append(target)
                    created.append(name)
            body = "\n".join(lines) + "\n"
            tmp = path.with_suffix(".env.tmp")
            fd = os.open(tmp, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
            try:
                os.write(fd, body.encode("utf-8"))
                os.fsync(fd)
            finally:
                os.close(fd)
            os.chmod(tmp, 0o600)
            os.replace(tmp, path)
        finally:
            fcntl.flock(lock_fd, fcntl.LOCK_UN)
    finally:
        os.close(lock_fd)
    return {"created": created, "updated": updated}


def secrets_read(path: Path, name: str) -> str | None:
    """Đọc một slot (khoá dùng chung, không cản bean đọc/ghi)."""
    lock_path = path.with_suffix(".env.lock")
    lock_fd = os.open(lock_path, os.O_RDWR | os.O_CREAT, 0o600)
    try:
        fcntl.flock(lock_fd, fcntl.LOCK_SH)
        try:
            if not path.exists():
                return None
            for line in path.read_text(encoding="utf-8").splitlines():
                if "=" not in line or line.lstrip().startswith("#"):
                    continue
                key, _, value = line.partition("=")
                if key.strip() == name:
                    return value
        finally:
            fcntl.flock(lock_fd, fcntl.LOCK_UN)
    finally:
        os.close(lock_fd)
    return None


def exchange_token(
    client_id: str, client_secret: str, fields: dict[str, str]
) -> dict:
    basic = base64.b64encode(f"{client_id}:{client_secret}".encode()).decode()
    body = urllib.parse.urlencode(fields).encode("ascii")
    request = urllib.request.Request(
        TOKEN_URL,
        data=body,
        method="POST",
        headers={
            "Authorization": f"Basic {basic}",
            "Content-Type": "application/x-www-form-urlencoded",
            "Accept": "application/json",
        },
    )
    try:
        with urllib.request.urlopen(request, timeout=30) as response:
            return json.loads(response.read().decode("utf-8"))
    except urllib.error.HTTPError as error:
        detail = error.read().decode("utf-8", errors="replace")
        sys.exit(f"X từ chối đổi token (HTTP {error.code}): {detail}")
    except urllib.error.URLError as error:
        sys.exit(f"lỗi mạng tới {TOKEN_URL}: {error.reason}")


def apply_payload(
    path: Path,
    token_slot: str,
    refresh_slot: str,
    payload: dict,
) -> None:
    access = payload.get("access_token")
    if not access:
        sys.exit(f"phản hồi thiếu access_token: {list(payload.keys())}")
    refresh = payload.get("refresh_token")
    updates = {token_slot: access}
    if refresh:
        updates[refresh_slot] = refresh
    summary = secrets_update(path, updates)
    expires_in = int(payload.get("expires_in", 0))
    scope = payload.get("scope", "?")
    deadline = time.strftime(
        "%Y-%m-%d %H:%M:%S", time.localtime(time.time() + expires_in)
    )
    print(f"đã ghi secrets.env ({path}):")
    for name in summary["updated"]:
        print(f"  cập nhật slot {name}")
    for name in summary["created"]:
        print(f"  tạo mới slot {name}")
    if not refresh:
        print(
            "CẢNH BÁO: không nhận được refresh_token — kiểm tra app đã yêu cầu "
            "scope offline.access khi authorize."
        )
    print(f"scope: {scope}")
    print(f"token hết hạn sau {expires_in} giây (lúc ~{deadline}).")
    print("resolver bean đọc lại secrets.env mỗi lần publish — KHÔNG cần restart.")


def ask_client() -> tuple[str, str]:
    client_id = input("Client ID (hiện rõ): ").strip()
    if not client_id:
        sys.exit("lỗi: thiếu Client ID")
    client_secret = getpass.getpass("Client Secret (ẩn, không hiện): ").strip()
    if not client_secret:
        sys.exit("lỗi: thiếu Client Secret")
    return client_id, client_secret


def run_pkce(args: argparse.Namespace, secrets_path: Path) -> None:
    client_id, client_secret = ask_client()
    redirect = args.redirect
    if not redirect:
        typed = input(f"Callback URI [{DEFAULT_REDIRECT}]: ").strip()
        redirect = typed or DEFAULT_REDIRECT
    verifier, challenge = pkce_pair()
    state = base64.urlsafe_b64encode(os.urandom(24)).rstrip(b"=").decode("ascii")
    params = {
        "response_type": "code",
        "client_id": client_id,
        "redirect_uri": redirect,
        "scope": SCOPES,
        "state": state,
        "code_challenge": challenge,
        "code_challenge_method": "S256",
    }
    authorize = AUTHORIZE_URL + "?" + urllib.parse.urlencode(
        params, quote_via=urllib.parse.quote
    )
    print()
    print("1) Mở URL sau trong trình duyệt, đăng nhập và bấm Authorize:")
    print()
    print(authorize)
    print()
    print("2) Trình duyệt sẽ chuyển tới callback (trang có thể báo lỗi — bình thường).")
    pasted = input("3) Dán nguyên URL trên thanh địa chỉ (hoặc chỉ mã code): ").strip()
    parsed = urllib.parse.urlparse(pasted)
    query = urllib.parse.parse_qs(parsed.query)
    if "error" in query:
        description = query.get("error_description", ["?"])[0]
        sys.exit(f"X trả về lỗi authorize: {query['error'][0]} — {description}")
    if "code" in query:
        code = query["code"][0]
        received_state = query.get("state", [None])[0]
    else:
        code, received_state = pasted, None
    if not code:
        sys.exit("lỗi: không tìm thấy mã code trong URL đã dán")
    if received_state is not None and received_state != state:
        sys.exit("lỗi: state không khớp — từ chối (có thể là CSRF)")
    payload = exchange_token(
        client_id,
        client_secret,
        {
            "grant_type": "authorization_code",
            "code": code,
            "redirect_uri": redirect,
            "code_verifier": verifier,
        },
    )
    apply_payload(secrets_path, args.token_slot, args.refresh_slot, payload)


def run_refresh(args: argparse.Namespace, secrets_path: Path) -> None:
    refresh_token = secrets_read(secrets_path, args.refresh_slot)
    if not refresh_token:
        sys.exit(
            f"slot {args.refresh_slot} chưa có refresh token — chạy luồng PKCE "
            "trước (không có --refresh)."
        )
    client_id, client_secret = ask_client()
    payload = exchange_token(
        client_id,
        client_secret,
        {
            "grant_type": "refresh_token",
            "refresh_token": refresh_token,
        },
    )
    apply_payload(secrets_path, args.token_slot, args.refresh_slot, payload)


def self_test() -> None:
    assert pkce_challenge(RFC7636_VERIFIER) == RFC7636_CHALLENGE, "vector RFC 7636 sai"
    verifier, challenge = pkce_pair()
    assert len(verifier) == 86, "độ dài verifier không đúng 86"
    assert "=" not in verifier and "+" not in verifier and "/" not in verifier
    assert pkce_challenge(verifier) == challenge
    with tempfile.TemporaryDirectory() as tmp:
        path = Path(tmp) / "secrets.env"
        path.write_text("# Bean secrets\nA=1\nB=2\n", encoding="utf-8")
        summary = secrets_update(path, {"B": "x y", "C": "z"})
        raw = path.read_text(encoding="utf-8")
        assert "# Bean secrets" in raw and "A=1" in raw, "mất dòng khác"
        assert "B=x y" in raw and "B=2" not in raw, "ghi đè sai"
        assert "C=z" in raw
        assert oct(path.stat().st_mode & 0o777) == "0o600", "quyền file sai"
        assert summary == {"created": ["C"], "updated": ["B"]}, summary
        assert secrets_read(path, "B") == "x y"
        assert secrets_read(path, "KHONG_CO") is None
    print("self-test OK (PKCE RFC 7636 + secrets.env atomic 0600)")


def parse_args() -> argparse.Namespace:
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument(
        "--secrets", default=DEFAULT_SECRETS, help=f"đường dẫn secrets.env (mặc định {DEFAULT_SECRETS})"
    )
    parser.add_argument("--token-slot", default=DEFAULT_TOKEN_SLOT, help="slot access token")
    parser.add_argument(
        "--refresh-slot",
        default=None,
        help="slot refresh token (mặc định: token slot đổi đuôi _TOKEN → _REFRESH)",
    )
    parser.add_argument(
        "--redirect", default=None, help="callback URI khớp X Developer Portal"
    )
    parser.add_argument(
        "--refresh",
        action="store_true",
        help="gia hạn bằng refresh token đã lưu thay vì luồng PKCE",
    )
    parser.add_argument(
        "--self-test", action="store_true", help="tự kiểm tra PKCE + ghi secrets, không gọi mạng"
    )
    args = parser.parse_args()
    token_slot = args.token_slot
    args.refresh_slot = args.refresh_slot or (
        token_slot[: -len("_TOKEN")] + "_REFRESH"
        if token_slot.endswith("_TOKEN")
        else token_slot + "_REFRESH"
    )
    return args


def main() -> None:
    args = parse_args()
    if args.self_test:
        self_test()
        return
    secrets_path = Path(args.secrets).expanduser()
    if args.refresh:
        run_refresh(args, secrets_path)
    else:
        run_pkce(args, secrets_path)


if __name__ == "__main__":
    main()
