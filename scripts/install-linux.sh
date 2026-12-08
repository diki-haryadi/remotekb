#!/bin/sh
# Installs RemoteKB on Linux (the computer being controlled):
#   - remotekb (tray app) and rkb-server (CLI) into ~/.local/bin
#   - access to /dev/uinput for your user, through a "uinput" group
#   - an app-menu entry
# Run it from an extracted release archive, or from the source tree (it
# then builds with cargo). Needs sudo for the uinput rule.
set -e
cd "$(dirname "$0")"
if [ -x ./remotekb ]; then
    SRC=.
elif [ -x ../remotekb ]; then
    SRC=..
else
    cd ..
    cargo build --release -p rkb-app -p rkb-server
    SRC=target/release
fi

BIN_DIR="$HOME/.local/bin"
install -Dm755 "$SRC/remotekb" "$BIN_DIR/remotekb"
install -Dm755 "$SRC/rkb-server" "$BIN_DIR/rkb-server"
echo "Program dipasang di $BIN_DIR"

echo "Mengatur akses /dev/uinput (butuh sudo)…"
sudo groupadd -f uinput
sudo usermod -aG uinput "$USER"
echo 'KERNEL=="uinput", GROUP="uinput", MODE="0660", OPTIONS+="static_node=uinput"' |
    sudo tee /etc/udev/rules.d/60-remotekb-uinput.rules >/dev/null
echo uinput | sudo tee /etc/modules-load.d/remotekb-uinput.conf >/dev/null
sudo modprobe uinput
sudo udevadm control --reload-rules
sudo udevadm trigger --name-match=uinput || true

if command -v ufw >/dev/null 2>&1 && sudo ufw status | grep -q "Status: active"; then
    sudo ufw allow 24850/tcp comment RemoteKB >/dev/null
    echo "Port 24850/tcp dibuka di ufw"
fi

APPS="$HOME/.local/share/applications"
mkdir -p "$APPS"
cat > "$APPS/remotekb.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=RemoteKB
Comment=Kendalikan komputer ini dengan keyboard dan trackpad Mac
Exec=$BIN_DIR/remotekb
Icon=input-keyboard
Terminal=false
Categories=Utility;
DESKTOP

echo
echo "Selesai. Logout lalu login sekali (agar grup uinput aktif),"
echo "kemudian buka RemoteKB dari menu aplikasi."
echo "GNOME: pasang ekstensi 'AppIndicator and KStatusNotifierItem Support' untuk ikon tray."
