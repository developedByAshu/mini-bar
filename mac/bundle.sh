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
# Signs with the developer's code signing certificate when this Mac has it, with the hardened runtime.
# The designated requirement names the bundle id and that certificate, so macOS permissions
# (Accessibility, Screen Recording) carry across rebuilds and the updater can tell a real update by its
# signer. Without the certificate it signs ad hoc, still with the hardened runtime, and the requirement
# names the bundle id only. The helper is signed first, as it sits inside the app's signature.
identity="${MAC_SIGN_IDENTITY:-developedByAshu Code Signing}"
sign() {
    bundle_id="$1" path="$2"
    if [ -n "$leaf" ]; then
        codesign --force --options runtime --sign "$identity" -r="designated => identifier \"$bundle_id\" and certificate leaf = H\"$leaf\"" "$path"
    else
        codesign --force --options runtime --sign - -r="designated => identifier \"$bundle_id\"" "$path"
    fi
}
leaf=""
if security find-identity -p codesigning | grep -qF "\"$identity\""; then
    leaf="$(security find-certificate -c "$identity" -Z | awk '/SHA-1 hash:/ { print $3; exit }')"
fi
if [ -z "$leaf" ]; then
    echo "WARNING: code signing identity \"$identity\" not found, signing ad hoc. Updates from a signed build will not install over this one." >&2
fi
sign com.developedbyashu.minibar.helper "$helper"
sign com.developedbyashu.minibar "$app"
echo "Built $root/$app"
