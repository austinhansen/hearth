# --- build: fully static musl binary ---
FROM rust:1-alpine AS build
RUN apk add --no-cache musl-dev
WORKDIR /src

# Dependencies first, in their own layer, built against a placeholder main.rs, so an
# ordinary commit only recompiles Hearth itself.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs \
 && cargo build --release --locked \
 && rm -rf src

# build.rs embeds static/ into the binary.
COPY build.rs build.rs
COPY src src
COPY static static
COPY templates templates
COPY migrations migrations
# touch: COPY keeps the files' original mtimes, which can be older than the placeholder
# build, and cargo would then reuse the placeholder binary.
RUN touch src/main.rs \
 && cargo build --release --locked \
 && mkdir -p /out/data

# --- runtime: just the binary ---
FROM scratch
COPY --from=build /src/target/release/hearth /hearth
# Hearth's SQLite database, secret key and uploaded images live here. Owned by the runtime user
# so a named volume mounted at /data is writable with no setup.
COPY --from=build --chown=65534:65534 /out/data /data
ENV HEARTH_DATA_DIR=/data
VOLUME /data
USER 65534:65534
EXPOSE 7575
ENTRYPOINT ["/hearth"]
