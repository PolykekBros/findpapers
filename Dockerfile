FROM rust:1-bookworm AS build

WORKDIR /src
RUN apt-get update \
    && apt-get install --no-install-recommends -y libssl-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release -p paper-server

FROM debian:bookworm-slim

RUN apt-get update \
    && apt-get install --no-install-recommends -y ca-certificates libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home app \
    && mkdir -p /var/lib/findpapers \
    && chown app:app /var/lib/findpapers

WORKDIR /app
COPY --from=build /src/target/release/paper-server /usr/local/bin/paper-server

ENV PAPERS_BIND=0.0.0.0:8080 \
    PAPERS_DATA_DIR=/var/lib/findpapers
EXPOSE 8080
VOLUME ["/var/lib/findpapers"]
USER app
ENTRYPOINT ["paper-server"]
