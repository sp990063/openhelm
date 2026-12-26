# Stage 1: Angular 22.3 production build
FROM node:24-alpine AS frontend-builder
WORKDIR /app/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY frontend/ ./
RUN npx ng build --configuration production && \
    test -f dist/openhelm/browser/index.html

# Stage 2: Rust release build with embedded frontend, SQLx migrations, and CJK PDF font
FROM rust:1-alpine AS rust-builder
RUN apk add --no-cache musl-dev gcc curl
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY migrations ./migrations
COPY --from=frontend-builder /app/frontend/dist/openhelm/browser ./frontend/dist/openhelm/browser
RUN cargo build --release --bin openhelm-server && \
    strip /app/target/release/openhelm-server

# Stage 3: Minimal Alpine runtime (< 80 MB)
FROM alpine:latest AS runtime
RUN apk add --no-cache ca-certificates libgcc postgresql-client && \
    addgroup -g 10001 -S openhelm && \
    adduser -u 10001 -S -G openhelm -H -s /sbin/nologin openhelm && \
    mkdir -p /app /data/files && \
    chown -R openhelm:openhelm /app /data
COPY --from=rust-builder /app/target/release/openhelm-server /usr/local/bin/openhelm-server
WORKDIR /app
USER openhelm
ENV OPENHELM_LISTEN_ADDR=0.0.0.0:8080 \
    OPENHELM_FILES_DIR=/data/files \
    RUST_LOG=info,openhelm_server=info
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 \
  CMD wget -qO- http://127.0.0.1:8080/healthz >/dev/null || exit 1
ENTRYPOINT ["/usr/local/bin/openhelm-server"]
