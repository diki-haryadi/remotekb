#!/bin/sh
# Builds dist/RemoteKB.app, a menu-bar app for macOS.
#
#   scripts/bundle-macos.sh             # this Mac's architecture
#   UNIVERSAL=1 scripts/bundle-macos.sh # Apple silicon + Intel
#   INSTALL=1 scripts/bundle-macos.sh   # also copy to ~/Applications
set -e
cd "$(dirname "$0")/.."

if [ -n "$UNIVERSAL" ]; then
    cargo build --release -p rkb-app --target aarch64-apple-darwin
    cargo build --release -p rkb-app --target x86_64-apple-darwin
    BIN=target/remotekb-universal
    lipo -create -output "$BIN" \
        target/aarch64-apple-darwin/release/remotekb \
        target/x86_64-apple-darwin/release/remotekb
else
    cargo build --release -p rkb-app
    BIN=target/release/remotekb
fi

VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
APP=dist/RemoteKB.app
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS"
cp "$BIN" "$APP/Contents/MacOS/RemoteKB"
cat > "$APP/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>RemoteKB</string>
    <key>CFBundleDisplayName</key><string>RemoteKB</string>
    <key>CFBundleIdentifier</key><string>com.remotekb.app</string>
    <key>CFBundleExecutable</key><string>RemoteKB</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSUIElement</key><true/>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSLocalNetworkUsageDescription</key>
    <string>RemoteKB mengirim keyboard dan trackpad ke komputer lain di jaringan lokal.</string>
</dict>
</plist>
PLIST

# Ad-hoc signature. By default macOS pins an ad-hoc app's permissions to the
# binary's exact hash, so every rebuild would lose Accessibility / Input
# Monitoring. A designated requirement on the bundle id keeps them.
codesign --force --sign - --identifier com.remotekb.app \
    --requirements '=designated => identifier "com.remotekb.app"' "$APP"
echo "Dibuat: $APP"

if [ -n "$INSTALL" ]; then
    mkdir -p "$HOME/Applications"
    rm -rf "$HOME/Applications/RemoteKB.app"
    cp -R "$APP" "$HOME/Applications/"
    echo "Dipasang: $HOME/Applications/RemoteKB.app"
fi
