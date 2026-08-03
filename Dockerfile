# Build Stage
FROM rust:latest AS builder

WORKDIR /usr/src/pmr-bot

# Install build dependencies for OpenSSL and PKG
RUN apt-get update && apt-get install -y pkg-config libssl-dev && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY src ./src

RUN cargo build --release

# Runtime Stage (Ubuntu 24.04 supports GLIBC 2.39+, matching rust:latest builder)
FROM ubuntu:24.04

WORKDIR /app

# Install CA certificates for HTTPS connections to Discord and Google Sheets
RUN apt-get update && apt-get install -y ca-certificates && rm -rf /var/lib/apt/lists/*

COPY --from=builder /usr/src/pmr-bot/target/release/pmr-bot /app/pmr-bot

ENV RUST_LOG=info

CMD ["/app/pmr-bot"]
