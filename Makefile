PREFIX ?= /usr/local
BINS = dtwm dtpanel dtworld dtchat dtupdate dtfiles dtsettings dtmail dtdesk dtapps dtfurn dtnote dtpaint dtwidgets dtsaver dtsync dtcal dtbot dtlink dtshot dtcast dtterm dttop dtcalc dtclip dtview dttunes dtsearch dtlens dtrec dtreport dtblue dtopen

all:
	cargo build --release

install: all
	install -d $(DESTDIR)$(PREFIX)/bin $(DESTDIR)/usr/share/xsessions $(DESTDIR)/usr/share/applications
	cd target/release && install -m755 $(BINS) $(DESTDIR)$(PREFIX)/bin/
	install -m755 session/dialtone-session session/dialtone-window $(DESTDIR)$(PREFIX)/bin/
	install -m644 session/dialtone.desktop $(DESTDIR)/usr/share/xsessions/
	install -m644 session/dialtone-window.desktop session/dtnote.desktop session/dtpaint.desktop session/dtview.desktop session/dttunes.desktop session/dtfiles.desktop session/dialtone-mimeapps.list $(DESTDIR)/usr/share/applications/

# Try the whole desktop in a window without logging out (needs Xephyr).
# make try ARGS="--as anna --size 1024x768"
try: all
	cp session/dialtone-session session/dialtone-window target/release/
	target/release/dialtone-window $(ARGS)
