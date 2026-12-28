.PHONY: app test prepare-tex test-tex

TECTONIC ?= tectonic
prepare-tex:
	mkdir -p target/tex-cache
	install -m 755 "$$(command -v $(TECTONIC))" target/tectonic
	TECTONIC_CACHE_DIR="$(CURDIR)/target/tex-cache" target/tectonic --untrusted -r 0 -o target tests/fixtures/latex/smoke.tex

test-tex:
	cargo test --locked offline_math -- --ignored --nocapture

.PHONY: test-editor
test-editor:
	cargo test --locked performance_
	cargo test --locked randomized_edit_history_and_incremental_parse
	cargo test --locked long_document_benchmark -- --ignored --nocapture
	cargo build --locked --features layout-test
	MOYINK_VIEWPORT_TEST=1 target/debug/moyink
	MOYINK_BOTTOM_TEST=1 target/debug/moyink
	MOYINK_FORMULA_TEST=1 target/debug/moyink

target/Moyink.icns: assets/icons/Moyink.png
	mkdir -p target/Moyink.iconset
	sips -z 16 16 $< --out target/Moyink.iconset/icon_16x16.png
	sips -z 32 32 $< --out target/Moyink.iconset/icon_16x16@2x.png
	sips -z 32 32 $< --out target/Moyink.iconset/icon_32x32.png
	sips -z 64 64 $< --out target/Moyink.iconset/icon_32x32@2x.png
	sips -z 128 128 $< --out target/Moyink.iconset/icon_128x128.png
	sips -z 256 256 $< --out target/Moyink.iconset/icon_128x128@2x.png
	sips -z 256 256 $< --out target/Moyink.iconset/icon_256x256.png
	sips -z 512 512 $< --out target/Moyink.iconset/icon_256x256@2x.png
	sips -z 512 512 $< --out target/Moyink.iconset/icon_512x512.png
	sips -z 1024 1024 $< --out target/Moyink.iconset/icon_512x512@2x.png
	iconutil -c icns target/Moyink.iconset -o $@

APP ?= target/墨页.app
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

.PHONY: dmg
dmg:
	bash packaging/macos/build.sh "$(VERSION)"

app: target/Moyink.icns
ifeq ($(MOYINK_PREBUILT),1)
	test -x target/release/moyink
else
	cargo build --release --locked -j 4
endif
	mkdir -p "$(APP)/Contents/MacOS"
	install -m 644 packaging/macos/Info.plist "$(APP)/Contents/Info.plist"
	plutil -replace CFBundleShortVersionString -string "$(VERSION)" "$(APP)/Contents/Info.plist"
	plutil -replace CFBundleVersion -string "$(VERSION)" "$(APP)/Contents/Info.plist"
	install -m 755 target/release/moyink "$(APP)/Contents/MacOS/moyink"
	install -m 755 target/tectonic "$(APP)/Contents/MacOS/tectonic"
ifeq ($(MOYINK_LOCAL_EXPORT),1)
	install -m 755 target/pandoc target/typst "$(APP)/Contents/MacOS/"
	codesign --force --sign - "$(APP)/Contents/MacOS/pandoc"
	codesign --force --sign - "$(APP)/Contents/MacOS/typst"
endif
	mkdir -p "$(APP)/Contents/Resources"
	install -m 644 target/Moyink.icns "$(APP)/Contents/Resources/Moyink.icns"
	ditto target/tex-cache "$(APP)/Contents/Resources/tex-cache"
	codesign --force --sign - "$(APP)/Contents/MacOS/tectonic"
	codesign --force --sign - "$(APP)"
	codesign --verify "$(APP)"
	touch "$(APP)"

test:
	cargo test --locked --manifest-path core/Cargo.toml
