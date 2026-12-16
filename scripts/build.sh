#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

root=$(cd -- "$(dirname -- "$0")/.." && pwd)
cd "$root"
build_dir=${CARGO_TARGET_DIR:-"$root/target"}
cargo rustc --target-dir "$build_dir" --locked --release --features oxp --lib --crate-type cdylib
cargo build --target-dir "$build_dir" --locked --release --features bridge --bin oxiguitar-midi-bridge

mkdir -p dist
stage=$(mktemp -d "$root/dist/.build.XXXXXXXX")
trap 'rm -rf -- "$stage"' EXIT
install -m 0644 manifest.json "$stage/manifest.json"
install -m 0755 "$build_dir/release/liboxiguitar_midi_out.so" "$stage/plugin.so"
tar --format=ustar --mtime=@0 --owner=0 --group=0 --numeric-owner \
    -C "$stage" -cf "$stage/oxiguitar-midi-out.oxp" manifest.json plugin.so
install -m 0755 "$build_dir/release/oxiguitar-midi-bridge" "$stage/oxiguitar-midi-bridge"
(cd "$stage" && sha256sum oxiguitar-midi-out.oxp oxiguitar-midi-bridge > SHA256SUMS)
for artifact in oxiguitar-midi-out.oxp oxiguitar-midi-bridge SHA256SUMS; do
    mv -f -- "$stage/$artifact" "dist/$artifact"
done
