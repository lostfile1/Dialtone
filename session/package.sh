#!/bin/sh
# Pack the built programs into dist/. Usage: session/package.sh VERSION
set -eu
cd "$(dirname "$0")/.."
NAME="dialtone-$1-linux-$(uname -m)"
rm -rf "dist/$NAME"
mkdir -p "dist/$NAME/bin"
for b in dtwm dtpanel dtdesk dtapps dtworld dtchat dtupdate dtfiles dtsettings dtmail dtfurn dtnote dtpaint dtwidgets dtsaver dtsync dtcal dtbot dtlink dtshot dtcast dtterm dttop dtcalc dtclip dtview dttunes dtvideo dtdoc dtgreet dtprint dtclock dtmemo dtpack dtpeople dtsearch dtlens dtrec dtreport dtblue dtopen; do
    cp "target/release/$b" "dist/$NAME/bin/"
done
cp session/dialtone-session session/dialtone-window "dist/$NAME/bin/"
cp session/install.sh session/dialtone.desktop session/dialtone-window.desktop session/dtnote.desktop session/dtpaint.desktop session/dtview.desktop session/dttunes.desktop session/dtvideo.desktop session/dtdoc.desktop session/dialtone-greeter.desktop session/dtfiles.desktop session/dialtone-mimeapps.list README.md LICENSE CHANGELOG.md "dist/$NAME/"
cp -r docs examples "dist/$NAME/"
tar -C dist -czf "dist/$NAME.tar.gz" "$NAME"
rm -rf "dist/$NAME"
echo "dist/$NAME.tar.gz"
