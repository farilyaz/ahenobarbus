#!/bin/sh
# Builds what people download, in dist/: one small archive per chip.
set -eu
cd "$(dirname "$0")/.."
rm -rf dist && mkdir dist
# Leave the folders of whoever builds this out of the program.
CARGO_ENCODED_RUSTFLAGS=$(printf -- '--remap-path-prefix=%s=/build\037--remap-path-prefix=%s=/build/aheno' "$HOME" "$PWD")
export CARGO_ENCODED_RUSTFLAGS
for pair in arm64:aarch64 x86_64:x86_64; do
    chip=${pair%%:*} target=${pair##*:}-apple-darwin
    cargo build --release --locked --target "$target"
    mkdir "dist/$chip"
    cp "target/$target/release/aheno" LICENSE "dist/$chip/"
    codesign --force --sign - "dist/$chip/aheno"
    ! strings "dist/$chip/aheno" | grep "$HOME" || { echo "the program names your home folder"; exit 1; }
    tar cJf "dist/aheno-$chip.tar.xz" -C "dist/$chip" aheno LICENSE
    (cd dist && shasum -a 256 "aheno-$chip.tar.xz" >"aheno-$chip.tar.xz.sha256" && rm -r "$chip")
done
ls -l dist
