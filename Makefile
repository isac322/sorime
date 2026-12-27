PREFIX ?= /usr/local
BINDIR = $(PREFIX)/bin
LIBDIR = $(PREFIX)/lib/sorime
APPDIR = $(PREFIX)/share/applications
LOCALEDIR = $(PREFIX)/share/locale

# Local models compute with: vulkan, cuda, rocm, cpu. none: without local models.
LOCAL ?= vulkan
# Set for a package: local models run on every processor and use what it can, not only on the one that builds.
EVERY_PROCESSOR ?=

APPS = sorime sorime-proxy sorime-settings
BINS = $(APPS) $(if $(filter none,$(LOCAL)),,sorime-local)
LANGUAGES = $(basename $(notdir $(wildcard po/*.po)))
comma = ,
XGETTEXT = xgettext --from-code=UTF-8 --keyword --keyword=tr --keyword=n --keyword=trf --package-name=sorime --no-location

build:
	cargo build --release --locked
ifneq ($(LOCAL),none)
	$(if $(EVERY_PROCESSOR),TRANSCRIBE_CMAKE_ARGS="-DGGML_CPU_ALL_VARIANTS=ON $$TRANSCRIBE_CMAKE_ARGS") \
		cargo build --release --locked -p sorime-local --features "$(filter-out cpu,$(LOCAL)) $(if $(EVERY_PROCESSOR),every-processor)"
endif

install:
	for b in $(BINS); do install -Dm755 target/release/$$b "$(DESTDIR)$(BINDIR)/$$b" || exit 1; done
	$(if $(EVERY_PROCESSOR),install -d "$(DESTDIR)$(LIBDIR)" && cp -df --preserve=mode$(comma)links target/lib-sorime/* "$(DESTDIR)$(LIBDIR)")
	install -d "$(DESTDIR)$(APPDIR)"
	for b in $(APPS); do sed 's|@BINDIR@|$(BINDIR)|' data/$$b.desktop.in > "$(DESTDIR)$(APPDIR)/$$b.desktop" || exit 1; done
	for l in $(LANGUAGES); do \
		install -d "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES" && \
		msgfmt --check-format -o "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES/sorime.mo" po/$$l.po || exit 1; done

uninstall:
	for b in $(APPS) sorime-local; do rm -f "$(DESTDIR)$(BINDIR)/$$b" "$(DESTDIR)$(APPDIR)/$$b.desktop"; done
	rm -rf "$(DESTDIR)$(LIBDIR)"
	for l in $(LANGUAGES); do rm -f "$(DESTDIR)$(LOCALEDIR)/$$l/LC_MESSAGES/sorime.mo"; done

# The template of all messages. The sources of all programs count.
POT = po/sorime.pot
pot:
	$(XGETTEXT) -L Rust -o $(POT) $(sort $(shell find dictate/src local/src proxy/src settings/src -name '*.rs'))
	$(XGETTEXT) -L JavaScript -j -o $(POT) $(sort $(wildcard settings/qml/*.qml))

# Brings the template and all translations up to date with the sources.
po: pot
	for l in $(LANGUAGES); do msgmerge -q --update --backup=none --no-fuzzy-matching po/$$l.po $(POT) || exit 1; done

# The invariants, see INVARIANTS.md.
check:
	tests/check.sh
	cargo clippy --release --locked --workspace $(if $(filter none,$(LOCAL)),--exclude sorime-local) --all-targets -- -D warnings
	cargo test --release --locked --workspace $(if $(filter none,$(LOCAL)),--exclude sorime-local)

e2e:
	tests/e2e/run.sh

.PHONY: build install uninstall pot po check e2e
