.PHONY: app test prepare-tex test-tex

TECTONIC ?= tectonic
prepare-tex:
	mkdir -p target/tex-cache
	install -m 755 "$$(command -v $(TECTONIC))" target/tectonic
	TECTONIC_CACHE_DIR="$(CURDIR)/target/tex-cache" target/tectonic --untrusted -r 0 -o target tests/fixtures/latex/smoke.tex

test-tex:
	cargo test --locked offline_math -- --ignored --nocapture

target/Inkstone.icns: assets/icons/Inkstone.png
	mkdir -p target/Inkstone.iconset
	sips -z 16 16 $< --out target/Inkstone.iconset/icon_16x16.png
	sips -z 32 32 $< --out target/Inkstone.iconset/icon_16x16@2x.png
	sips -z 32 32 $< --out target/Inkstone.iconset/icon_32x32.png
	sips -z 64 64 $< --out target/Inkstone.iconset/icon_32x32@2x.png
	sips -z 128 128 $< --out target/Inkstone.iconset/icon_128x128.png
	sips -z 256 256 $< --out target/Inkstone.iconset/icon_128x128@2x.png
	sips -z 256 256 $< --out target/Inkstone.iconset/icon_256x256.png
	sips -z 512 512 $< --out target/Inkstone.iconset/icon_256x256@2x.png
	sips -z 512 512 $< --out target/Inkstone.iconset/icon_512x512.png
	sips -z 1024 1024 $< --out target/Inkstone.iconset/icon_512x512@2x.png
	iconutil -c icns target/Inkstone.iconset -o $@

APP ?= target/墨页.app
VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

.PHONY: dmg
dmg:
	bash packaging/macos/build.sh "$(VERSION)"

app: target/Inkstone.icns
ifeq ($(INKSTONE_PREBUILT),1)
	test -x target/release/inkstone
else
	cargo build --release --locked -j 4
endif
	mkdir -p "$(APP)/Contents/MacOS"
	install -m 644 packaging/macos/Info.plist "$(APP)/Contents/Info.plist"
	plutil -replace CFBundleShortVersionString -string "$(VERSION)" "$(APP)/Contents/Info.plist"
	plutil -replace CFBundleVersion -string "$(VERSION)" "$(APP)/Contents/Info.plist"
	install -m 755 target/release/inkstone "$(APP)/Contents/MacOS/inkstone"
	install -m 755 target/tectonic "$(APP)/Contents/MacOS/tectonic"
	mkdir -p "$(APP)/Contents/Resources"
	install -m 644 target/Inkstone.icns "$(APP)/Contents/Resources/Inkstone.icns"
	ditto target/tex-cache "$(APP)/Contents/Resources/tex-cache"
	codesign --force --sign - "$(APP)/Contents/MacOS/tectonic"
	codesign --force --sign - "$(APP)"
	codesign --verify "$(APP)"
	touch "$(APP)"

test:
	cargo test --locked --manifest-path core/Cargo.toml
