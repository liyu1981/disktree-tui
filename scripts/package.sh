#!/bin/sh
# Build a release tarball with the license files and a SHA-256 checksum.
#
# usage: scripts/package.sh [target]
#   target defaults to the host triple (e.g. x86_64-unknown-linux-gnu)
set -eu

version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -1)
target=${1:-$(rustc -vV | sed -n 's/^host: //p')}
name="disktree-tui-v${version}-${target}"
out="dist"

echo "packaging ${name}"
cargo build --release --target "${target}"

rm -rf "${out}/${name}"
mkdir -p "${out}/${name}"
cp "target/${target}/release/disktree-tui" "${out}/${name}/"
cp README.md LICENSE NOTICE "${out}/${name}/"

tar -C "${out}" -czf "${out}/${name}.tar.gz" "${name}"
(
  cd "${out}"
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "${name}.tar.gz" > "${name}.tar.gz.sha256"
  else
    shasum -a 256 "${name}.tar.gz" > "${name}.tar.gz.sha256"
  fi
)
echo "wrote ${out}/${name}.tar.gz"
cat "${out}/${name}.tar.gz.sha256"
