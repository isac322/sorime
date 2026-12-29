PREFIX ?= /usr/local
BINDIR = $(PREFIX)/bin
LIBDIR = $(PREFIX)/lib/sorime
APPDIR = $(PREFIX)/share/applications
LOCALEDIR = $(PREFIX)/share/locale
ICONDIR = $(PREFIX)/share/icons/hicolor/scalable/status

# Local models compute with: vulkan, cuda, rocm, cpu. none: without local models.
LOCAL ?= vulkan
# Set for a package: local models run on every processor and use what it can, not only on the one that builds.
EVERY_PROCESSOR ?=

APPS = sorime sorime-proxy sorime-settings
# The training of wake words needs a graphics card with Vulkan.
TRAIN = $(if $(filter vulkan,$(LOCAL)),sorime-train)
BINS = $(APPS) sorime-wake $(if $(filter none,$(LOCAL)),,sorime-local) $(TRAIN)
LANGUAGES = $(basename $(notdir $(wildcard po/*.po)))
comma = ,
XGETTEXT = xgettext --from-code=UTF-8 --keyword --keyword=tr --keyword=n --keyword=trf --package-name=sorime --no-location

build:
	$(if $(EVERY_PROCESSOR),TRANSCRIBE_CMAKE_ARGS="-DGGML_CPU_ALL_VARIANTS=ON $$TRANSCRIBE_CMAKE_ARGS") \
		cargo build --release --locked $(BINS:%=-p %) $(if $(filter none,$(LOCAL)),,--features "$(patsubst %,sorime-local/%,$(filter-out cpu,$(LOCAL)) $(if $(EVERY_PROCESSOR),every-processor))")

install:
	for b in $(BINS); do install -Dm755 target/release/$$b "$(DESTDIR)$(BINDIR)/$$b" || exit 1; done
	$(if $(EVERY_PROCESSOR),install -d "$(DESTDIR)$(LIBDIR)" && cp -df --preserve=mode$(comma)links target/lib-sorime/* "$(DESTDIR)$(LIBDIR)")
	install -d "$(DESTDIR)$(APPDIR)"
	for b in $(APPS); do sed 's|@BINDIR@|$(BINDIR)|' data/$$b.desktop.in > "$(DESTDIR)$(APPDIR)/$$b.desktop" || exit 1; done
	for l in $(LANGUAGES); do \
		install -d "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES" && \
		msgfmt --check-format -o "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES/sorime.mo" po/$$l.po || exit 1; done
	install -d "$(DESTDIR)$(ICONDIR)" && install -m644 data/icons/*.svg "$(DESTDIR)$(ICONDIR)"

uninstall:
	for b in $(APPS) sorime-local sorime-wake sorime-train; do rm -f "$(DESTDIR)$(BINDIR)/$$b" "$(DESTDIR)$(APPDIR)/$$b.desktop"; done
	rm -rf "$(DESTDIR)$(LIBDIR)"
	rm -f "$(DESTDIR)$(ICONDIR)"/sorime-*.svg
	for l in $(LANGUAGES); do rm -f "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES/sorime.mo"; done

# The archive of a release, which is unpacked into /usr/local. It has no directories, because unpacking
# would change the rights of those that exist.
NAME = sorime-$(shell sed -n 's/^version = "\(.*\)"$$/\1/p' Cargo.toml)-$(shell uname -m)-linux
ROOT = target/dist/usr/local
LICENSES = $(ROOT)/share/licenses/sorime
dist:
	rm -rf target/dist
	$(MAKE) build EVERY_PROCESSOR=1
	$(MAKE) install EVERY_PROCESSOR=1 PREFIX=/usr/local DESTDIR=target/dist
	find $(ROOT)/bin $(ROOT)/lib -type f -exec strip --strip-unneeded {} +
	install -Dm644 LICENSE $(LICENSES)/LICENSE
	# The programs contain these crates, and most licenses ask for a copy of their text.
	cargo metadata --locked --format-version 1 --filter-platform $(shell uname -m)-unknown-linux-gnu | \
		jq -r '.packages[] | select(.source) | "\(.name)-\(.version) \(.manifest_path)"' | \
		while read -r crate manifest; do \
			find "$${manifest%/*}" -maxdepth 1 -type f \( -iname '*licen[sc]e*' -o -iname 'copying*' -o -iname 'notice*' \) \
				-exec install -Dm644 -t "$(LICENSES)/crates/$$crate" {} + || exit 1; done
	install -d dist
	cd $(ROOT) && find * ! -type d | sort | \
		tar --create --gzip --file $(CURDIR)/dist/$(NAME).tar.gz --owner 0 --group 0 --transform 's,^,$(NAME)/,S' --files-from -

# The template of all messages. The sources of all programs count.
POT = po/sorime.pot
pot:
	$(XGETTEXT) -L Rust -o $(POT) $(sort $(shell find dictate/src local/src proxy/src settings/src train/src wake/src -name '*.rs'))
	$(XGETTEXT) -L JavaScript -j -o $(POT) $(sort $(wildcard settings/qml/*.qml))

# Brings the template and all translations up to date with the sources.
po: pot
	for l in $(LANGUAGES); do msgmerge -q --update --backup=none --no-fuzzy-matching po/$$l.po $(POT) || exit 1; done

# The invariants, see INVARIANTS.md.
check:
	tests/check.sh
	cargo clippy --release --locked --workspace --all-targets -- -D warnings
	cargo test --release --locked --workspace

e2e:
	tests/e2e/run.sh

.PHONY: build install uninstall dist pot po check e2e
