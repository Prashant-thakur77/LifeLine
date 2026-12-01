#!/usr/bin/env python3
"""Refuses a build that imports a WASI version newer than OutLayer's workers provide.

OutLayer's worker links WASI with Wasmtime 36, which provides WASI 0.2.6 (its
crates/wasi/src/p2/wit/deps/cli/command.wit says `package wasi:cli@0.2.6`). A component
that imports a newer 0.2.x isn't instantiated at all: on 1 December 2026 the Rust 1.100
build failed on OutLayer testnet with "Failed to instantiate component".

    python3 check-imports.py health-check.wasm
"""
import re
import sys

NEWEST = (0, 2, 6)


def versions(wasm: bytes) -> dict:
    found = {}
    for name, version in re.findall(rb"(wasi:[a-z-]+/[a-z-]+)@([0-9]+\.[0-9]+\.[0-9]+)", wasm):
        found.setdefault(tuple(int(x) for x in version.split(b".")), set()).add(name.decode())
    return found


def main() -> int:
    found = versions(open(sys.argv[1], "rb").read())
    if not found:
        print("no WASI imports found: is this a wasm32-wasip2 component?", file=sys.stderr)
        return 1
    newer = {v: names for v, names in found.items() if v > NEWEST}
    if newer:
        for v, names in sorted(newer.items()):
            print(f"imports WASI {'.'.join(map(str, v))}, newer than OutLayer's {'.'.join(map(str, NEWEST))}: {', '.join(sorted(names))}", file=sys.stderr)
        return 1
    print(f"WASI imports at most {'.'.join(map(str, max(found)))}, within OutLayer's {'.'.join(map(str, NEWEST))}", file=sys.stderr)
    return 0


if __name__ == "__main__":
    sys.exit(main())
