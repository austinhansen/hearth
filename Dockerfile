# --- build: fully static musl binary ---
# Compiled by Debian's Rust, targeting musl. Rust on Alpine runs with musl's memory allocator,
# which made compiling Hearth about 4.5 times slower (150s against 34s for Hearth itself).
FROM rust:1 AS build
ARG TARGETARCH
RUN apt-get update && apt-get install -y --no-install-recommends musl-tools && rm -rf /var/lib/apt/lists/* \
 && case "$TARGETARCH" in arm64) t=aarch64-unknown-linux-musl ;; *) t=x86_64-unknown-linux-musl ;; esac \
 && echo "$t" > /rust-target && rustup target add "$t"
WORKDIR /src

# Dependencies first, in their own layer, built against a placeholder main.rs, so an
# ordinary commit only recompiles Hearth itself.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
 && cargo build --release --locked --target "$(cat /rust-target)" \
 && rm -rf src

# build.rs embeds static/ into the binary.
COPY build.rs build.rs
COPY src src
COPY static static
COPY templates templates
COPY migrations migrations
# touch: COPY keeps the files' original mtimes, which can be older than the placeholder
# build, and cargo would then reuse the placeholder binary.
# rm target: this layer is rebuilt on every commit, so leaving the build folder in it only
# makes CI upload hundreds of MB of cache that's never used again.
RUN touch src/main.rs \
 && cargo build --release --locked --target "$(cat /rust-target)" \
 && mkdir -p /out/data && cp "target/$(cat /rust-target)/release/hearth" /out/hearth \
 && rm -rf target

# --- runtime: just the binary ---
FROM scratch
COPY --from=build /out/hearth /hearth
# Hearth's SQLite database, secret key and uploaded images live here. Owned by the runtime user
# so a named volume mounted at /data is writable with no setup.
COPY --from=build --chown=65534:65534 /out/data /data
ENV HEARTH_DATA_DIR=/data
VOLUME /data
USER 65534:65534
EXPOSE 7575
# There's no shell or curl in the image, so the binary checks itself: it asks /healthz, which
# also checks the database answers.
HEALTHCHECK --interval=30s --timeout=10s --start-period=20s --retries=3 CMD ["/hearth", "healthcheck"]
ENTRYPOINT ["/hearth"]
