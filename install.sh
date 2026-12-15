#!/bin/sh
# Install dvlg on Linux:
#
#   curl -fsSL https://raw.githubusercontent.com/lucifer955/dvlg-cli/main/install.sh | sh
#
# Options (environment variables):
#   DVLG_VERSION=v0.2.0       install a specific release instead of the latest
#   DVLG_INSTALL_DIR=~/bin    install somewhere else (default: /usr/local/bin, or
#                             ~/.local/bin when sudo is not available)
set -eu

REPO="lucifer955/dvlg-cli"
VERSION="${DVLG_VERSION:-latest}"

fail() {
    echo "dvlg install: $*" >&2
    exit 1
}

if [ -n "${DVLG_BASE_URL:-}" ]; then
    BASE_URL="$DVLG_BASE_URL"
elif [ "$VERSION" = "latest" ]; then
    BASE_URL="https://github.com/$REPO/releases/latest/download"
else
    BASE_URL="https://github.com/$REPO/releases/download/$VERSION"
fi

[ "$(uname -s)" = "Linux" ] || fail "only Linux is supported."
case "$(uname -m)" in
    x86_64 | amd64) ARCH=x86_64 ;;
    aarch64 | arm64) ARCH=aarch64 ;;
    *) fail "unsupported CPU architecture: $(uname -m)" ;;
esac
ASSET="dvlg-$ARCH-linux.tar.gz"

download() {
    if command -v curl >/dev/null 2>&1; then
        curl -fsSL "$1" -o "$2"
    elif command -v wget >/dev/null 2>&1; then
        wget -q "$1" -O "$2"
    else
        fail "curl or wget is required."
    fi
}

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

echo "Downloading $ASSET ($VERSION)..."
download "$BASE_URL/$ASSET" "$TMP/$ASSET" || fail "download failed: $BASE_URL/$ASSET"
download "$BASE_URL/$ASSET.sha256" "$TMP/$ASSET.sha256" || fail "checksum download failed."
(cd "$TMP" && sha256sum -c "$ASSET.sha256" >/dev/null 2>&1) || fail "checksum mismatch; not installing."
tar -xzf "$TMP/$ASSET" -C "$TMP"

SUDO=""
if [ -n "${DVLG_INSTALL_DIR:-}" ]; then
    DIR="$DVLG_INSTALL_DIR"
elif [ -w /usr/local/bin ]; then
    DIR=/usr/local/bin
elif command -v sudo >/dev/null 2>&1; then
    DIR=/usr/local/bin
    SUDO=sudo
    echo "Installing to $DIR (needs sudo)..."
else
    DIR="$HOME/.local/bin"
fi

$SUDO mkdir -p "$DIR"
$SUDO install -m 755 "$TMP/dvlg" "$DIR/dvlg"
echo "Installed $("$DIR/dvlg" --version) to $DIR/dvlg"

case ":$PATH:" in
    *":$DIR:"*) ;;
    *) echo "Note: $DIR is not on your PATH. Add it to ~/.bashrc:  export PATH=\"$DIR:\$PATH\"" ;;
esac
command -v git >/dev/null 2>&1 || echo "Note: dvlg needs git: sudo apt install git"
command -v gh >/dev/null 2>&1 || echo "Note: to sync with GitHub, install gh: sudo apt install gh"

echo
echo "Next: run 'dvlg setup'"
