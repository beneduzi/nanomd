#!/bin/sh
# Build and install nanomd. Usage: ./install.sh [--as-nano] [PREFIX]
# Default prefix: ~/.local
set -eu
cd "$(dirname "$0")"
AS_NANO=0
if [ "${1:-}" = "--as-nano" ]; then AS_NANO=1; shift; fi
PREFIX="${1:-$HOME/.local}"
cargo build --release
mkdir -p "$PREFIX/bin"
install -m 0755 target/release/nanomd "$PREFIX/bin/nanomd"
if [ "$AS_NANO" = 1 ]; then
    ln -sf nanomd "$PREFIX/bin/nano"
    echo "installed $PREFIX/bin/nanomd and symlink $PREFIX/bin/nano"
else
    echo "installed $PREFIX/bin/nanomd"
fi
