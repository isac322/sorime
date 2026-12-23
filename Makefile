PREFIX ?= /usr/local
BINDIR = $(PREFIX)/bin
APPDIR = $(PREFIX)/share/applications
LOCALEDIR = $(PREFIX)/share/locale

BINS = sorime sorime-proxy sorime-settings
LANGUAGES = $(basename $(notdir $(wildcard po/*.po)))
XGETTEXT = xgettext --from-code=UTF-8 --keyword --keyword=tr --keyword=trf --package-name=sorime --no-location

build:
	cargo build --release --locked

install:
	for b in $(BINS); do install -Dm755 target/release/$$b "$(DESTDIR)$(BINDIR)/$$b" || exit 1; done
	install -d "$(DESTDIR)$(APPDIR)"
	for b in $(BINS); do sed 's|@BINDIR@|$(BINDIR)|' data/$$b.desktop.in > "$(DESTDIR)$(APPDIR)/$$b.desktop" || exit 1; done
	for l in $(LANGUAGES); do \
		install -d "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES" && \
		msgfmt --check-format -o "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES/sorime.mo" po/$$l.po || exit 1; done

uninstall:
	for b in $(BINS); do rm -f "$(DESTDIR)$(BINDIR)/$$b" "$(DESTDIR)$(APPDIR)/$$b.desktop"; done
	for l in $(LANGUAGES); do rm -f "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES/sorime.mo"; done

# Brings the template and all translations up to date with the sources.
po:
	$(XGETTEXT) -L Rust -o po/sorime.pot dictate/src/*.rs settings/src/*.rs
	$(XGETTEXT) -L JavaScript -j -o po/sorime.pot settings/qml/*.qml
	for l in $(LANGUAGES); do msgmerge -q --update --backup=none --no-fuzzy-matching po/$$l.po po/sorime.pot || exit 1; done

.PHONY: build install uninstall po
