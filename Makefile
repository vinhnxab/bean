# Bean — Makefile (agents.md mục 3.3)
#
# Mục tiêu: `make check` là cổng chất lượng duy nhất của mỗi milestone.
SHELL := /bin/bash
CARGO ?= cargo
PNPM ?= pnpm
WEB_DIR := web
BIN := bean

.DEFAULT_GOAL := help

.PHONY: help types check-rust check-web check-brand check audit build build-headless e2e e2e-ui smoke-scheduler eval \
        fmt lint test dev-web run-chat clean clean-build-cache

help: ## In danh sách target
	@grep -hE '^[a-zA-Z0-9_-]+:.*?## ' $(MAKEFILE_LIST) \
		| awk 'BEGIN{FS=":.*?## "}{printf "  \033[36m%-16s\033[0m %s\n", $$1, $$2}'

types: ## Sinh và kiểm tra kiểu TypeScript từ Rust (ts-rs)
	$(CARGO) test --workspace export_bindings --locked
	git diff --exit-code -- web/src/api/generated

check-rust: ## cargo fmt + clippy + test toàn workspace + kiểm tra kiểu sinh
	$(CARGO) fmt --all --check
	$(CARGO) clippy --workspace --all-targets -- -D warnings
	$(CARGO) test --workspace --locked
	$(MAKE) types

check-web: ## Biome + tsc + vitest + build production
	cd $(WEB_DIR) && $(PNPM) exec biome check .
	cd $(WEB_DIR) && $(PNPM) exec tsc --noEmit
	cd $(WEB_DIR) && $(PNPM) exec vitest run
	$(MAKE) check-brand
	cd $(WEB_DIR) && $(PNPM) build

# Tài nguyên thương hiệu là **sinh ra**, nên phải chống trường hợp commit ảnh cũ
# còn nằm trong repo: đổi `bean.png` mà quên chạy `pnpm brand` thì mọi thứ vẫn
# xanh, chỉ có mắt người thấy — cùng lớp lỗi với favicon bị cắt tai trước đây
# (favicon nay cũng là ảnh badge PNG, sinh cùng `pnpm brand`).
# Sinh lại rồi `git diff --exit-code` y hệt cách `make types` chặn kiểu TS lệch.
check-brand:
	cd $(WEB_DIR) && $(PNPM) brand
	git diff --exit-code -- web/public

check: check-rust check-web ## Cổng chất lượng của mỗi milestone

# Các ignore dưới đây là cảnh báo unmaintained (informational), không phải lỗ hổng
# runtime, và đều KHÔNG có bản vá. Giữ tường minh để `make audit` không báo pass giả.
# - RUSTSEC-2026-0173: aquamarine, transitive qua teloxide 0.17 (latest hiện tại).
# - RUSTSEC-2026-0543 / RUSTSEC-2026-0555: chrono + chrono-tz (chronotope ngừng bảo
#   trì 2026-09-14). chrono là direct dep của 7 crate VÀ transitive qua teloxide,
#   nên dù migrate workspace sang jiff thì Cargo.lock vẫn chứa chrono — advisory
#   vẫn bắn cho tới khi teloxide đổi phụ thuộc. Đường dài: theo dõi teloxide hoặc
#   thay kênh Telegram; quyết định migrate sang jiff/time cần duyệt riêng (quy tắc 4).
# - RUSTSEC-2026-0620 (curve25519-dalek 4.x) / RUSTSEC-2026-0387 (crypto-bigint
#   0.5) / RUSTSEC-2025-0141 (bincode 1.3 unmaintained) / RUSTSEC-2026-0441
#   (pin-utils unmaintained): cả bốn nằm trong cây phụ thuộc `webrtc 0.11`
#   (webrtc-dtls/webrtc-util — bean-streamer M35/M36). Bản vá nằm ở các bản major
#   mới (curve25519-dalek 5, crypto-bigint 0.7, webrtc 0.21) — nâng cấp webrtc là
#   migration riêng, không gộp vào milestone khác (quy tắc 1). Đường dài: theo dõi
#   webrtc-rs; hai advisory có mã CVE (timing/AVX-512) chỉ chạm tới mã hoá
#   TLS-DTLS của relay streamer, không phải đường auth của Bean.

audit: ## cargo audit (strict) + pnpm audit --prod
	@set -e; \
	if command -v cargo-audit >/dev/null 2>&1; then \
		$(CARGO) audit -D warnings \
			--ignore RUSTSEC-2026-0173 \
			--ignore RUSTSEC-2026-0543 \
			--ignore RUSTSEC-2026-0555 \
			--ignore RUSTSEC-2026-0620 \
			--ignore RUSTSEC-2026-0387 \
			--ignore RUSTSEC-2025-0141 \
			--ignore RUSTSEC-2026-0441; \
	elif command -v cargo-deny >/dev/null 2>&1; then \
		$(CARGO) deny check advisories; \
	else \
		echo "cần cài cargo-audit hoặc cargo-deny để chạy audit Rust" >&2; \
		exit 1; \
	fi
	cd $(WEB_DIR) && $(PNPM) audit --prod

# Dọn build cache KHÔNG dùng cho production (pitfall 29 trong AGENTS.md):
# `target/debug` là kẻ phình nhất (từng lên 130GB) và các target cross-compile
# còn sót. KHÔNG BAO GIỜ xóa `target/release`: binary production đang chạy từ đó
# + symlink `~/.local/bin/bean` trỏ vào; build mới đè binary in-place, tiến trình
# cũ vẫn chạy inode cũ đến khi restart.
clean-build-cache: ## Xóa target/debug + cross-compile cũ (giữ nguyên target/release)
	rm -rf target/debug target/aarch64-apple-darwin target/x86_64-apple-darwin target/flycheck0 target/tmp

build: clean-build-cache ## Build web -> build Rust release (UI embedded, locked)
	cd $(WEB_DIR) && $(PNPM) build
	$(CARGO) build --release --locked -p $(BIN) --features ui

build-headless: clean-build-cache ## Build Rust release without UI, no Node required
	$(CARGO) build --release --locked --no-default-features

e2e: ## Binary E2E: login -> chat -> confirm -> Stop -> reconnect Sync
	$(CARGO) test --locked -p $(BIN) --test m16_e2e -- --nocapture
	$(CARGO) test --locked -p bean-channels allowlist_blocks_unknown_user_without_reply -- --nocapture

e2e-ui: ## Playwright E2E UI (Chrome that) tren bean serve --fake-llm; khong cham du lieu that
	cd $(WEB_DIR) && $(PNPM) exec playwright test

smoke-scheduler: ## M16 scheduler smoke: 1 virtual hour with 1ms tick
	$(CARGO) test --locked -p bean-core --test scheduler one_hour_scheduler_smoke_with_fast_tick -- --nocapture

eval: ## Chạy bộ task eval (FakeProvider) — đường cơ sở chất lượng agent
	$(CARGO) test --locked -p bean-eval

fmt: ## Định dạng code
	$(CARGO) fmt --all
	cd $(WEB_DIR) && $(PNPM) exec biome check --write .

lint: ## Chỉ lint
	$(CARGO) clippy --workspace --all-targets -- -D warnings
	cd $(WEB_DIR) && $(PNPM) exec biome check .

test: ## Chạy test
	$(CARGO) test --workspace --locked
	cd $(WEB_DIR) && $(PNPM) exec vitest run

dev-web: ## Vite dev server (proxy /api -> 127.0.0.1:7878)
	cd $(WEB_DIR) && $(PNPM) dev

run-chat: ## REPL CLI (dùng FakeProvider/echo khi chưa có API key)
	$(CARGO) run -p $(BIN) -- chat

clean:
	$(CARGO) clean
	rm -rf $(WEB_DIR)/dist $(WEB_DIR)/coverage
