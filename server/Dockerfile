# syntax=docker/dockerfile:1
FROM rust:1-bookworm AS build
ENV CARGO_BUILD_JOBS=2
WORKDIR /work
COPY Cargo.toml Cargo.lock ./
COPY crates/ crates/
COPY src-tauri/Cargo.toml src-tauri/
COPY server/Cargo.toml server/
# The other workspace members only participate in lockfile resolution.
# Cache compiled dependencies in a normal layer for remote BuildKit caches.
RUN set -eu; for member in crates/plugin crates/anim-ui crates/ui crates/ota-tool src-tauri server; do \
        mkdir -p "$member/src"; touch "$member/src/lib.rs"; \
    done; touch crates/plugin/build.rs; \
    cargo build --locked --release -p burnout-server --lib; \
    cargo clean --release -p burnout-server
COPY server/ server/
RUN cargo build --locked --release -p burnout-server --bin burnout-server

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /work/target/release/burnout-server /usr/local/bin/burnout-server
USER 65532:65532
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/burnout-server"]
CMD ["serve"]
HEALTHCHECK --interval=15s --timeout=5s --start-period=10s --retries=3 CMD ["/usr/local/bin/burnout-server","healthcheck"]
