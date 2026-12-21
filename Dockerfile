# syntax=docker/dockerfile:1.7
# Build context: repository root (`docker build -f Dockerfile .`).

FROM node:22-bookworm-slim AS web-build
WORKDIR /src/web
RUN corepack enable && corepack prepare pnpm@11.13.1 --activate
COPY web/package.json web/pnpm-lock.yaml web/pnpm-workspace.yaml ./
RUN pnpm install --frozen-lockfile
COPY web/ ./
RUN pnpm build

FROM rust:1.98-bookworm AS rust-build
WORKDIR /src
COPY . ./
COPY --from=web-build /src/web/dist web/dist
# Remote builder (Fly/Depot) có RAM thấp hơn máy dev: release build workspace này với
# lto="thin" + nhiều rustc song song bị OOM (chết giữa lúc compile bean-marketing,
# exit 137). Giới hạn 2 jobs và tắt LTO cho bản Docker — binary to hơn không đáng kể.
# Cache mounts (BuildKit) giữ registry + target giữa các lần build: lần build sau chỉ
# compile phần còn thiếu thay vì chạy lại từ đầu.
ENV CARGO_BUILD_JOBS=2 CARGO_PROFILE_RELEASE_LTO=false
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked -p bean --features ui \
    && cp target/release/bean /src/bean-staged
# File trong cache mount biến mất khi mount được unmount — phải copy ra lớp thường
# ngay trong cùng RUN, runtime stage mới lấy được.

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install --no-install-recommends -y ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && groupadd --system --gid 10001 bean \
    && useradd --system --uid 10001 --gid bean --home-dir /var/lib/bean --create-home bean
COPY --from=rust-build /src/bean-staged /usr/local/bin/bean
# CMD trỏ tới /etc/bean/bean.toml — file này phải có trong image, nếu không serve
# chạy với cấu hình mặc định (bind 127.0.0.1, không PG URL) và chết ngay → 502.
RUN install -d -m 0755 /etc/bean
COPY deploy/fly/bean-fly.toml /etc/bean/bean.toml
RUN install -d -o 10001 -g 10001 -m 0700 /var/lib/bean /srv/bean/workspace
WORKDIR /srv/bean
USER 10001:10001
ENV RUST_LOG=info,bean_security=warn
EXPOSE 7878
VOLUME ["/var/lib/bean", "/srv/bean/workspace"]
ENTRYPOINT ["/usr/local/bin/bean"]
CMD ["--config", "/etc/bean/bean.toml", "serve"]
