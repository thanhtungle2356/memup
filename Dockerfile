# Stage 1: Build release binary with dependency layer caching
FROM rust:1-slim-bookworm AS builder

WORKDIR /src

# Copy manifests first to cache dependency compilation
COPY Cargo.toml Cargo.lock ./
COPY crates/core/Cargo.toml crates/core/Cargo.toml
COPY crates/server/Cargo.toml crates/server/Cargo.toml
COPY crates/cli/Cargo.toml crates/cli/Cargo.toml

# Dummy sources to pre-build workspace dependencies
RUN mkdir -p crates/core/src crates/server/src crates/cli/src \
    && echo "pub fn _dummy() {}" > crates/core/src/lib.rs \
    && echo "fn main() {}" > crates/server/src/main.rs \
    && echo "fn main() {}" > crates/cli/src/main.rs \
    && cargo build --release -p server \
    && rm -rf crates/core/src crates/server/src crates/cli/src

# Copy actual source code and build final release binary
COPY crates crates
RUN touch crates/core/src/lib.rs crates/server/src/main.rs \
    && cargo build --release -p server

# Stage 2: Minimal runtime image
FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --create-home --uid 10001 appuser

WORKDIR /app
COPY --from=builder /src/target/release/server /app/server
COPY web /app/web
RUN chown -R appuser:appuser /app

USER appuser
EXPOSE 8080
CMD ["/app/server"]
