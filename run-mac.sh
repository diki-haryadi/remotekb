#!/bin/sh
# Start the Mac client with the key from .env.
# Usage: ./run-mac.sh <windows-ip> [rkb-mac options]
set -e
cd "$(dirname "$0")"
if [ -f .env ]; then set -a; . ./.env; set +a; fi
cargo build --release -q -p rkb-mac
exec ./target/release/rkb-mac "$@"
