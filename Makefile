PREFIX ?= /usr/local
BINS = dtwm dtpanel dtworld dtfiles dtsettings dtmail dtdesk dtapps dtfurn dtnote dtpaint dtwidgets dtsaver dtsync dtcal dtbot

all:
	cargo build --release

install: all
	install -d $(DESTDIR)$(PREFIX)/bin $(DESTDIR)/usr/share/xsessions
	cd target/release && install -m755 $(BINS) $(DESTDIR)$(PREFIX)/bin/
	install -m755 session/dialtone-session $(DESTDIR)$(PREFIX)/bin/
	install -m644 session/dialtone.desktop $(DESTDIR)/usr/share/xsessions/

# Try the whole desktop in a window without logging out (needs Xephyr)
try: all
	Xephyr :9 -screen 1024x768 & X=$$!; sleep 1; \
	cp session/dialtone-session target/release/; \
	DISPLAY=:9 target/release/dialtone-session; kill $$X
