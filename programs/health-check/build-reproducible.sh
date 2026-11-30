#!/usr/bin/env bash
# The OutLayer program's reproducible build (docs/v2-design.md §6, step A7, risk R6).
#
#   programs/health-check/build-reproducible.sh [out.wasm]
#
# - Only committed source: `git archive` of HEAD's programs/health-check, so an edit that
#   isn't committed can't change the bytes. It refuses to run with uncommitted changes there.
# - A Rust image pinned by digest, and every crate at the exact version and checksum in
#   Cargo.lock (`--locked`).
# - A fresh container each time: no cache, no target/ from an earlier build.
# - Paths remapped, so the wasm holds no path from the machine or the container.
# Prints the wasm's SHA-256, the hash OutLayer pins the program by.
set -euo pipefail

# rust:1.100.0-slim-trixie, read from Docker Hub on 30 November 2026 (multi-platform index).
IMAGE="rust:1.100.0-slim-trixie@sha256:24516ae4487ab804e3db145c93f7240e58e225587ab9b7c62ea31a218727bf67"

cd "$(git rev-parse --show-toplevel)"
if [ -n "$(git status --porcelain -- programs/health-check)" ]; then
  echo "programs/health-check has uncommitted changes: commit them first, so the build is of a commit" >&2
  exit 1
fi
OUT="${1:-health-check.wasm}"
echo "building programs/health-check at $(git rev-parse HEAD) in $IMAGE" >&2

git archive --format=tar "HEAD:programs/health-check" |
  docker run --rm -i --platform linux/amd64 -e CARGO_INCREMENTAL=0 -e SOURCE_DATE_EPOCH=0 "$IMAGE" sh -euc '
    mkdir /build && tar -x -C /build && cd /build
    rustup target add wasm32-wasip2 >&2
    rustc -vV >&2
    RUSTFLAGS="--remap-path-prefix=/build=/health-check --remap-path-prefix=$CARGO_HOME=/cargo --remap-path-prefix=$RUSTUP_HOME=/rustup" \
      cargo build --locked --release --target wasm32-wasip2 --bin health-check >&2
    base64 -w0 target/wasm32-wasip2/release/health-check.wasm
  ' | base64 -d > "$OUT"

sha256sum "$OUT"
