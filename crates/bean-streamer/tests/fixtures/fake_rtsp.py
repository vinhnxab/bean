#!/usr/bin/env python3
"""Minimal fake RTSP server: OPTIONS/DESCRIBE/SETUP/PLAY, no auth, no media.

Purpose: let bean-streamer's /api/offer reach the WebRTC answer so the browser
ICE/DTLS path can be probed without a real camera. Used only by the manual
probe in tests/fixtures/chrome_probe.mjs — not part of the shipped binary.

    python3 tests/fixtures/fake_rtsp.py
    cargo run -- --listen 127.0.0.1 --port-free...
"""

import asyncio

SDP = (
    "v=0\r\n"
    "o=- 0 0 IN IP4 127.0.0.1\r\n"
    "s=fake\r\n"
    "t=0 0\r\n"
    "m=video 0 RTP/AVP 96\r\n"
    "a=rtpmap:96 H264/90000\r\n"
    "a=control:trackID=0\r\n"
)


def response(cseq: str, extra: str, body: bytes = b"") -> bytes:
    payload = f"RTSP/1.0 200 OK\r\nCSeq: {cseq}\r\n{extra}"
    if body:
        payload += f"Content-Length: {len(body)}\r\n"
    payload += "\r\n"
    return payload.encode("latin1") + body


async def handle(reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
    try:
        while True:
            head = (await reader.readuntil(b"\r\n\r\n")).decode("latin1")
            method = head.split(" ")[0]
            cseq = next(
                (
                    line.split(":", 1)[1].strip()
                    for line in head.splitlines()
                    if line.lower().startswith("cseq:")
                ),
                "0",
            )
            if method == "OPTIONS":
                payload = response(cseq, "Public: OPTIONS, DESCRIBE, SETUP, PLAY\r\n")
            elif method == "DESCRIBE":
                payload = response(cseq, "Content-Type: application/sdp\r\n", SDP.encode())
            elif method == "SETUP":
                payload = response(
                    cseq,
                    "Session: 12345678;timeout=30\r\n"
                    "Transport: RTP/AVP/TCP;interleaved=0-1\r\n",
                )
            elif method == "PLAY":
                payload = response(
                    cseq,
                    "Session: 12345678\r\n"
                    "RTP-Info: url=trackID=0;seq=1;rtptime=0\r\n",
                )
            else:
                payload = response(cseq, "")
            writer.write(payload)
            await writer.drain()
    except (asyncio.IncompleteReadError, ConnectionResetError):
        pass
    finally:
        writer.close()


async def main() -> None:
    server = await asyncio.start_server(handle, "127.0.0.1", 8554)
    print("fake rtsp listening on 127.0.0.1:8554", flush=True)
    async with server:
        await server.serve_forever()


asyncio.run(main())
