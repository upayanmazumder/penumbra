#!/usr/bin/env bash
# Installs a pinned nfpm into /usr/local/bin and checks its SHA-256 sum.
set -euo pipefail

version=2.49.2
case "$(uname -m)" in
  x86_64) file=nfpm_${version}_Linux_x86_64.tar.gz
          sum=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15 ;;
  aarch64) file=nfpm_${version}_Linux_arm64.tar.gz
           sum=c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde ;;
  *) echo "Unsupported machine: $(uname -m)" >&2; exit 1 ;;
esac

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
curl -fsSL -o "$tmp/$file" "https://github.com/goreleaser/nfpm/releases/download/v$version/$file"
echo "$sum  $tmp/$file" | sha256sum -c -
tar -xzf "$tmp/$file" -C "$tmp" nfpm
sudo install -m 0755 "$tmp/nfpm" /usr/local/bin/nfpm
