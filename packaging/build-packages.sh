#!/usr/bin/env bash
# Builds the tarball, deb and rpm files in dist-out/. Usage: build-packages.sh <version> <x86_64|aarch64>
set -euo pipefail

version=${1:?usage: build-packages.sh <version> <x86_64|aarch64>}
arch=${2:?usage: build-packages.sh <version> <x86_64|aarch64>}
case $arch in
  x86_64) goarch=amd64 ;;
  aarch64) goarch=arm64 ;;
  *) echo "Unknown architecture: $arch" >&2; exit 2 ;;
esac

cd "$(dirname "$0")/.."
out=dist-out
rm -rf stage "$out"
mkdir -p "$out"

make install DESTDIR="$PWD/stage" PREFIX=/usr

tarball="penumbra-$version-$arch-linux.tar.zst"
tar --sort=name --owner=0 --group=0 --numeric-owner -C stage -cf - . | zstd -19 -T0 -o "$out/$tarball"

command -v nfpm >/dev/null || { echo "nfpm is missing. See .github/workflows/release.yml." >&2; exit 1; }
export NFPM_VERSION="$version" NFPM_ARCH="$goarch"
nfpm package --config packaging/nfpm.yaml --packager deb --target "$out/"
nfpm package --config packaging/nfpm.yaml --packager rpm --target "$out/"

(cd "$out" && sha256sum -- * > "SHA256SUMS-$arch")
ls -l "$out"
