#!/bin/sh
# Pack the server by itself into dist/. Usage: server/package.sh VERSION
# It is linked with nothing outside itself, so it runs on any Linux.
set -eu
cd "$(dirname "$0")/.."
ARCH=$(uname -m)
TARGET="$ARCH-unknown-linux-musl"
rustup target add "$TARGET"
cargo build --release --locked --target "$TARGET" -p dialtoned -p dtbot
NAME="dialtone-server-$1-linux-$ARCH"
rm -rf "dist/$NAME"
mkdir -p "dist/$NAME"
cp "target/$TARGET/release/dialtoned" "target/$TARGET/release/dtbot" server/install.sh server/dialtone-world "server/dialtone@.service" "server/dialtone-bot@.service" server/dialtone-update.path server/dialtone-update.service server/README.md LICENSE "dist/$NAME/"
cp -r examples "dist/$NAME/"
tar -C dist -czf "dist/$NAME.tar.gz" "$NAME"
rm -rf "dist/$NAME"
echo "dist/$NAME.tar.gz"
