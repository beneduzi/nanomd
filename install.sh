#!/bin/sh
# Build and install nanomd. Usage: ./install.sh [--as-nano] [--gui] [PREFIX]
# Default prefix: ~/.local
set -eu
cd "$(dirname "$0")"
AS_NANO=0
WITH_GUI=0
PREFIX="${PREFIX:-$HOME/.local}"
for arg in "$@"; do
    case "$arg" in
        --as-nano) AS_NANO=1 ;;
        --gui) WITH_GUI=1 ;;
        -*) echo "usage: $0 [--as-nano] [--gui] [PREFIX]" >&2; exit 2 ;;
        *) PREFIX="$arg" ;;
    esac
done
cargo build --release
mkdir -p "$PREFIX/bin"
install -m 0755 target/release/nanomd "$PREFIX/bin/nanomd"
if [ "$AS_NANO" = 1 ]; then
    ln -sf nanomd "$PREFIX/bin/nano"
    echo "installed $PREFIX/bin/nanomd and symlink $PREFIX/bin/nano"
else
    echo "installed $PREFIX/bin/nanomd"
fi
if [ "$WITH_GUI" = 1 ]; then
    (cd gui && cargo tauri build --no-bundle)
    install -m 0755 target/release/nanomd-gui "$PREFIX/bin/nanomd-gui"
    echo "installed $PREFIX/bin/nanomd-gui"
fi
