#!/bin/sh
# Builds target/mac/MiniBar.app for Apple Silicon, with its helper inside. Run from anywhere.
set -e
root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
[ -n "$SKIP_TESTS" ] || cargo test -p minibar-shared
cargo build --release --target aarch64-apple-darwin -p minibar-mac --bin MiniBar --bin MiniBarHelper
version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)"
app="target/mac/MiniBar.app"
helper="$app/Contents/Helpers/MiniBarHelper.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources" "$helper/Contents/MacOS"
cp target/aarch64-apple-darwin/release/MiniBar "$app/Contents/MacOS/MiniBar"
cp target/aarch64-apple-darwin/release/MiniBarHelper "$helper/Contents/MacOS/MiniBarHelper"
sed "s/VERSION_PLACEHOLDER/$version/g" mac/Info.plist > "$app/Contents/Info.plist"
sed "s/VERSION_PLACEHOLDER/$version/g" mac/HelperInfo.plist > "$helper/Contents/Info.plist"
if [ -f shared/assets/minibar.png ]; then
    icons="$(mktemp -d)/MiniBar.iconset"
    mkdir -p "$icons"
    for size in 16 32 128 256 512; do
        sips -z "$size" "$size" shared/assets/minibar.png --out "$icons/icon_${size}x${size}.png" > /dev/null
        double=$((size * 2))
        sips -z "$double" "$double" shared/assets/minibar.png --out "$icons/icon_${size}x${size}@2x.png" > /dev/null
    done
    iconutil -c icns "$icons" -o "$app/Contents/Resources/MiniBar.icns"
fi
# Ad hoc signing pins macOS permissions (Accessibility) to one exact build, so every rebuild would lose
# them. A requirement on the bundle id keeps them across rebuilds. The helper is signed first, as it
# sits inside the app's signature.
codesign --force --sign - -r='designated => identifier "com.developedbyashu.minibar.helper"' "$helper"
codesign --force --sign - -r='designated => identifier "com.developedbyashu.minibar"' "$app"
echo "Built $root/$app"
