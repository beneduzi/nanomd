#!/bin/sh
# Run every automated check: unit tests, PTY parity tests against GNU nano 9.4,
# preview feature tests and extended feature tests.
set -eu
cd "$(dirname "$0")/.."
cargo test --lib
cargo build
python3 tests/parity_tmux.py
python3 tests/preview_tmux.py
python3 tests/feature_tmux.py
