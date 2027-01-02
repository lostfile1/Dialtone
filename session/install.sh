#!/bin/sh
# Install Dialtone from a ready-made download.
#   sudo ./install.sh              into /usr/local
#   sudo ./install.sh --uninstall  take it out again (your own files stay)
set -eu
cd "$(dirname "$0")"
PREFIX="${PREFIX:-/usr/local}"
ROOT="${DESTDIR:-}"
BINS="dtwm dtpanel dtdesk dtapps dtworld dtchat dtupdate dtfiles dtsettings dtmail dtfurn dtnote dtpaint dtwidgets dtsaver dtsync dtcal dtbot dtlink dtshot dtcast dtterm dttop dtcalc dtclip dtview dttunes dtvideo dtdoc dtgreet dtprint dtclock dtmemo dtpack dtpeople dtsearch dtlens dtrec dtreport dtblue dtopen dialtone-session dialtone-window"
SESSION="$ROOT/usr/share/xsessions/dialtone.desktop"
WINDOW="$ROOT/usr/share/applications/dialtone-window.desktop"
# so that other programs can open files with ours
MORE="dtnote.desktop dtpaint.desktop dtview.desktop dttunes.desktop dtvideo.desktop dtdoc.desktop dtfiles.desktop dialtone-mimeapps.list"
# the login screen, which LightDM only uses after: sudo dtgreet --on
GREETER="$ROOT/usr/share/xgreeters/dialtone-greeter.desktop"

if [ "${1:-}" = "--uninstall" ]; then
    for b in $BINS; do rm -f "$ROOT$PREFIX/bin/$b"; done
    rm -f "$SESSION" "$WINDOW" "$GREETER"
    [ -n "$ROOT" ] || rm -f /etc/lightdm/lightdm.conf.d/50-dialtone-greeter.conf
    for f in $MORE; do rm -f "$ROOT/usr/share/applications/$f"; done
    echo "Dialtone is removed. Your key and settings are still in ~/.config/dialtone."
    exit 0
fi
if [ -z "$ROOT" ] && [ "$(id -u)" != 0 ]; then
    echo "Run this with sudo: sudo ./install.sh" >&2
    exit 1
fi
mkdir -p "$ROOT$PREFIX/bin" "$ROOT/usr/share/xsessions" "$ROOT/usr/share/applications" "$ROOT/usr/share/xgreeters"
for b in $BINS; do install -m755 "bin/$b" "$ROOT$PREFIX/bin/$b"; done
sed "s|^Exec=.*|Exec=$PREFIX/bin/dialtone-session|" dialtone.desktop > "$SESSION"
sed "s|^Exec=.*|Exec=$PREFIX/bin/dialtone-window|" dialtone-window.desktop > "$WINDOW"
sed "s|^Exec=.*|Exec=$PREFIX/bin/dtgreet|" dialtone-greeter.desktop > "$GREETER"
chmod 644 "$SESSION" "$WINDOW" "$GREETER"
for f in $MORE; do install -m644 "$f" "$ROOT/usr/share/applications/$f"; done
echo "Installed. Log out and pick \"Dialtone\" at the login screen,"
echo "or run dtworld in the desktop you have. dialtone-window opens all of it in a window."
if [ -z "$ROOT" ] && [ -x "$PREFIX/bin/dialtoned" ] && [ ! -e /etc/systemd/system/dialtone@.service ]; then
    # it came with version 0.1; the server is a download of its own now
    rm -f "$PREFIX/bin/dialtoned"
fi
