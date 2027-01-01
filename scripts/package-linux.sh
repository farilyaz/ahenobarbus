#!/bin/sh
# Builds what people on Linux download, in dist/. One file that needs no library of the system.
# usage: scripts/package-linux.sh <x86_64|arm64>
set -eu
cd "$(dirname "$0")/.."
chip=$1
case "$chip" in
    x86_64) target=x86_64-unknown-linux-musl ;;
    arm64) target=aarch64-unknown-linux-musl ;;
    *) echo "x86_64 or arm64?" >&2; exit 2 ;;
esac
# Leave the folders of whoever builds this out of the program.
CARGO_ENCODED_RUSTFLAGS=$(printf -- '-Clinker=rust-lld\037--remap-path-prefix=%s=/build\037--remap-path-prefix=%s=/build/aheno' "$HOME" "$PWD")
export CARGO_ENCODED_RUSTFLAGS
cargo build --release --locked --target "$target"
mkdir -p "dist/$chip"
cp "${CARGO_TARGET_DIR:-target}/$target/release/aheno" LICENSE "dist/$chip/"
! strings "dist/$chip/aheno" | grep "$HOME" || { echo "the program names your home folder"; exit 1; }
file="aheno-linux-$chip.tar.gz"
tar czf "dist/$file" -C "dist/$chip" aheno LICENSE
rm -r "dist/$chip"
cd dist
if command -v sha256sum >/dev/null; then sha256sum "$file"; else shasum -a 256 "$file"; fi >"$file.sha256"
ls -l "$file"
