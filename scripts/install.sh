#!/usr/bin/env bash
# Install dtui from GitHub Releases.
#
# One-liner:
#   curl -fsSL https://raw.githubusercontent.com/liyu1981/disktree-tui/main/scripts/install.sh | bash
#
# Requires: curl, tar, and a writable ~/.local/bin (or set INSTALL_DIR).

set -euo pipefail

REPO="${DTUI_REPO:-liyu1981/disktree-tui}"
TAG="${DTUI_TAG:-latest}"
INSTALL_DIR="${DTUI_INSTALL_DIR:-$HOME/.local/bin}"
BIN_NAME="dtui"

case "$(uname -m)" in
  x86_64|amd64) ARCH="x86_64" ;;
  aarch64|arm64) ARCH="aarch64" ;;
  *) echo "Unsupported architecture: $(uname -m)" >&2; exit 1 ;;
esac

case "$(uname -s)" in
  Linux)   PLATFORM="unknown-linux-gnu" ;;
  Darwin)  PLATFORM="apple-darwin" ;;
  *) echo "Unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac

ASSET_SUFFIX="${ARCH}-${PLATFORM}.tar.gz"

# Resolve the `latest` tag to a concrete version, because the release assets embed the tag
# (dtui-<tag>-<target>.tar.gz). `releases/latest/download/...` won't find a versioned name.
if [ "$TAG" = "latest" ]; then
  TAG="$(curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" \
    | sed -n 's/.*"tag_name": *"\([^"]*\)".*/\1/p' | head -n1)"
  if [ -z "$TAG" ]; then
    echo "Could not resolve the latest release tag for ${REPO}." >&2
    exit 1
  fi
fi

ASSET="dtui-${TAG}-${ASSET_SUFFIX}"
URL="https://github.com/${REPO}/releases/download/${TAG}/${ASSET}"

mkdir -p "$INSTALL_DIR"

tmpdir="$(mktemp -d)"
trap 'rm -rf "$tmpdir"' EXIT

echo "Downloading ${URL} ..."
curl -fsSL "${URL}" -o "${tmpdir}/${ASSET}"
tar -xzf "${tmpdir}/${ASSET}" -C "${tmpdir}"

# Find the binary inside the archive (it may be nested in a directory).
found="$(find "${tmpdir}" -type f -name "${BIN_NAME}" | head -n1)"
if [ -z "${found}" ]; then
  echo "Binary '${BIN_NAME}' not found in archive." >&2
  exit 1
fi

install -m755 "${found}" "${INSTALL_DIR}/${BIN_NAME}"

echo "Installed ${BIN_NAME} to ${INSTALL_DIR}/${BIN_NAME}"
echo "Make sure ${INSTALL_DIR} is on your PATH."
