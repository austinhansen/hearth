# The development image: Rust (from the dev container base) plus watchexec, for rebuild-on-save.
# Used by `dev/run.sh` and by the VS Code dev container. watchexec is the static musl build,
# which runs on any glibc. Debian trixie, because Forge needs glibc 2.39 or newer.
FROM mcr.microsoft.com/devcontainers/rust:1-trixie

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

# Forge, an optional compiler for `dev/run.sh --forge`. Unpacked by hand because its installer
# also adds a second Rust toolchain. To update it, change the version and both checksums (from
# the release's SHA256SUMS.txt).
ARG FORGE_VERSION=0.2.4
RUN arch="$(uname -m)" \
 && case "$arch" in \
      aarch64) sum=55b3be1b73b2505137e073317b2675deb224361936a485c5cb184f4ba46645da ;; \
      x86_64) sum=6b0e6654b2be9ce35cd112b078bda54972a7f4a0f5c24d34181b5aef10d503fd ;; \
      *) echo "no Forge release for $arch" >&2; exit 1 ;; \
    esac \
 && curl -fsSL -o /tmp/forge.tar.gz "https://github.com/0xtlt/forge/releases/download/v${FORGE_VERSION}/forge-v${FORGE_VERSION}-${arch}-unknown-linux-gnu.tar.gz" \
 && echo "$sum  /tmp/forge.tar.gz" | sha256sum -c - \
 && mkdir /opt/forge \
 && tar -xzf /tmp/forge.tar.gz -C /opt/forge --no-same-owner \
 && rm /tmp/forge.tar.gz \
 && ln -s /opt/forge/bin/forge /usr/local/bin/rforge
# Its build cache, kept in a volume.
ENV FORGE_HOME=/forge FORGE_BACKEND=/opt/forge/backend

# Mount points for the cache volumes, owned by the dev user so new volumes start out writable.
RUN mkdir -p /cargo-target /usr/local/cargo/registry /forge \
 && chown -R vscode /cargo-target /usr/local/cargo/registry /forge
USER vscode
