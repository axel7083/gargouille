# The environment the golden images are rendered in: CI's runner (Ubuntu 26.04) with the
# libraries of ci.yml's visual job and the toolchain of rust-toolchain.toml. Used by
# `cargo xtask visual --container` and `cargo xtask bless --container` (docs/testing.md); the
# pinned Mesa itself is downloaded by `cargo xtask visual`, into the target directory.
# libdrm2: the pinned Mesa's lavapipe links it, and CI's runner has it already.
FROM docker.io/library/ubuntu:26.04@sha256:59ece4bf6b7ecc5850550e13c2703fd252715fa4b0108bddb402651f68274c4c

RUN apt-get update \
 && apt-get install --yes --no-install-recommends \
      ca-certificates curl xz-utils git build-essential pkg-config \
      libfontconfig-dev libwayland-dev libxkbcommon-x11-dev libx11-xcb-dev libzstd-dev libvulkan1 libllvm22 \
      libdrm2 \
 && rm -rf /var/lib/apt/lists/*

# The channel of rust-toolchain.toml, passed by the xtask.
ARG RUST_TOOLCHAIN
# RUSTUP_TOOLCHAIN: rustup would otherwise add rust-toolchain.toml's rustfmt and clippy (not
# needed here) on every run, into the container's throwaway layer.
ENV RUSTUP_HOME=/usr/local/rustup CARGO_HOME=/usr/local/cargo PATH=/usr/local/cargo/bin:$PATH \
    RUSTUP_TOOLCHAIN=$RUST_TOOLCHAIN
RUN curl --proto '=https' --tlsv1.2 --fail --silent --show-error https://sh.rustup.rs \
      | sh -s -- -y --no-modify-path --profile minimal --default-toolchain "$RUST_TOOLCHAIN" \
 && chmod -R a+rX "$RUSTUP_HOME" "$CARGO_HOME"
