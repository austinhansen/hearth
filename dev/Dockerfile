# The development image: Rust (from the dev container base) plus watchexec, for rebuild-on-save.
# Used by `dev/run.sh` and by the VS Code dev container. watchexec is the static musl build,
# since the glibc build needs a newer glibc than Debian bookworm has.
FROM mcr.microsoft.com/devcontainers/rust:1-bookworm

ARG WATCHEXEC_VERSION=2.8.0
RUN arch="$(uname -m)" \
 && name="watchexec-${WATCHEXEC_VERSION}-${arch}-unknown-linux-musl" \
 && curl -fsSL "https://github.com/watchexec/watchexec/releases/download/v${WATCHEXEC_VERSION}/${name}.tar.xz" \
    | tar -xJ -C /usr/local/bin --strip-components=1 "${name}/watchexec" \
 && watchexec --version

# mold links much faster than the default linker, which is a good part of a small rebuild.
# Set here rather than in .cargo/config.toml so builds on the host are unaffected.
RUN apt-get update \
 && apt-get install -y --no-install-recommends mold \
 && rm -rf /var/lib/apt/lists/*
ENV RUSTFLAGS="-C link-arg=-fuse-ld=mold"

# Mount points for the cache volumes, owned by the dev user so new volumes start out writable.
RUN mkdir -p /cargo-target /usr/local/cargo/registry \
 && chown -R vscode /cargo-target /usr/local/cargo/registry
USER vscode
