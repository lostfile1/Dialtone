#!/bin/sh
# Install the Dialtone server: no screen, desktop or X11 needed.
#   sudo ./install.sh              install, or update to this version
#   sudo ./install.sh --uninstall  take it out (your worlds stay)
set -eu
cd "$(dirname "$0")"
[ "$(id -u)" = 0 ] || { echo "Run this with sudo: sudo ./install.sh" >&2; exit 1; }
command -v systemctl >/dev/null || {
    echo "This system doesn't use systemd. Copy ./dialtoned where you like and" >&2
    echo "start it yourself: ./dialtoned --name \"My Place\" --owner YOUR_KEY" >&2
    exit 1
}
running=$(systemctl list-units --plain --no-legend --state=active 'dialtone@*' 'dialtone-bot@*' | awk '{print $1}')
if [ "${1:-}" = "--uninstall" ]; then
    for u in $running; do systemctl disable --now "$u"; done
    systemctl disable --now dialtone-update.path 2>/dev/null || true
    rm -f /usr/local/bin/dialtoned /usr/local/bin/dialtone-world /usr/local/bin/dtbot \
        /etc/systemd/system/dialtone@.service /etc/systemd/system/dialtone-bot@.service \
        /etc/systemd/system/dialtone-update.path /etc/systemd/system/dialtone-update.service
    systemctl daemon-reload
    echo "The server is removed. Your worlds are still in /var/lib/dialtone,"
    echo "and their settings in /etc/dialtone."
    exit 0
fi
id dialtone >/dev/null 2>&1 || useradd --system --home-dir /var/lib/dialtone --shell /usr/sbin/nologin dialtone
install -d -o dialtone -g dialtone -m 700 /var/lib/dialtone /var/lib/dialtone/.wanted
install -d /etc/dialtone /etc/dialtone/bots
# put beside and then moved over, so a running world isn't disturbed
for f in dialtoned dialtone-world dtbot; do
    install -m 755 "$f" "/usr/local/bin/.$f.new"
    mv -f "/usr/local/bin/.$f.new" "/usr/local/bin/$f"
done
install -m 644 dialtone@.service dialtone-bot@.service dialtone-update.path dialtone-update.service /etc/systemd/system/
systemctl daemon-reload
systemctl enable --now dialtone-update.path 2>/dev/null || echo "/update in the chat won't work here; use: sudo dialtone-world update"
for u in $running; do systemctl restart "$u" && echo "restarted $u"; done
[ -n "$running" ] || echo "Installed. Now make a world: sudo dialtone-world new main --owner YOUR_KEY --title \"My Place\"
YOUR_KEY is what \`dtworld --whoami\` prints on the computer you play on."
