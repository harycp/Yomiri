# syntax=docker/dockerfile:1
FROM rust:1-bookworm AS builder
WORKDIR /workspace
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY apps/desktop/ apps/desktop/
RUN cargo build --locked --release --package yomiri-server --bin api

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=builder /workspace/target/release/api /usr/local/bin/yomiri-api
ENV APP_ENV=production SERVER_BIND_ADDR=0.0.0.0:8080
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/yomiri-api"]
