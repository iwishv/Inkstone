.PHONY: app test prepare-tex test-tex

TECTONIC ?= tectonic
prepare-tex:
	mkdir -p target/tex-cache
	install -m 755 "$$(command -v $(TECTONIC))" target/tectonic
	TECTONIC_CACHE_DIR="$(CURDIR)/target/tex-cache" target/tectonic --untrusted -r 0 -o target smoke.tex

test-tex:
	cargo test --locked offline_math -- --ignored --nocapture

target/Inkstone.icns: Inkstone.png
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

app: target/Inkstone.icns
	cargo build --release --locked -j 4
	mkdir -p "target/墨页.app/Contents/MacOS"
	install -m 644 Info.plist "target/墨页.app/Contents/Info.plist"
	install -m 755 target/release/inkstone "target/墨页.app/Contents/MacOS/inkstone"
	install -m 755 target/tectonic "target/墨页.app/Contents/MacOS/tectonic"
	mkdir -p "target/墨页.app/Contents/Resources"
	install -m 644 target/Inkstone.icns "target/墨页.app/Contents/Resources/Inkstone.icns"
	ditto target/tex-cache "target/墨页.app/Contents/Resources/tex-cache"
	codesign --force --sign - "target/墨页.app/Contents/MacOS/tectonic"
	codesign --force --sign - "target/墨页.app"
	codesign --verify "target/墨页.app"
	touch "target/墨页.app"

test:
	cargo test --locked --manifest-path core/Cargo.toml
