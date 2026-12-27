FROM rust:1-bookworm AS build

# Lower this (e.g. --build-arg CARGO_BUILD_JOBS=1) on memory-constrained builders.
ARG CARGO_BUILD_JOBS=2
ENV CARGO_BUILD_JOBS=${CARGO_BUILD_JOBS}

WORKDIR /src
RUN apt-get update \
    && apt-get install --no-install-recommends -y libssl-dev pkg-config \
    && rm -rf /var/lib/apt/lists/*

COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release -p paper-server

FROM debian:bookworm-slim

# weasyprint renders review-report.html into review-report.pdf; fonts-dejavu-core ships the
# Cyrillic coverage the Russian report needs.
RUN apt-get update \
    && apt-get install --no-install-recommends -y \
        ca-certificates \
        libssl3 \
        weasyprint \
        fonts-dejavu-core \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home app \
    && mkdir -p /var/lib/findpapers \
    && chown app:app /var/lib/findpapers

WORKDIR /app
COPY --from=build /src/target/release/paper-server /usr/local/bin/paper-server

ENV PAPERS_BIND=0.0.0.0:8080 \
    PAPERS_DATA_DIR=/var/lib/findpapers \
    PAPERS_PDF_REPORT=1
EXPOSE 8080
VOLUME ["/var/lib/findpapers"]
USER app
ENTRYPOINT ["paper-server"]
