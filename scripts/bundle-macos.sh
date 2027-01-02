#!/usr/bin/env bash
# Builds FerroGram.app. macOS shows notifications only for an application in a bundle.
#
#   scripts/bundle-macos.sh [folder] [profile]
#
# The bundle is signed for this computer only. To give it to others, sign and notarize it with a
# certificate of Apple.
set -euo pipefail
cd "$(dirname "$0")/.."
folder="${1:-target/macos}"
profile="${2:-release}"
source=crates/ferrogram-desktop

cargo build --profile "$profile" -p ferrogram-desktop
target="$(cargo metadata --format-version 1 --no-deps | plutil -extract target_directory raw -o - -)"
version="$(sed -n "/^\[workspace.package\]/,/^\[/s/^version = \"\(.*\)\"/\1/p" Cargo.toml)"

app="$folder/FerroGram.app"
rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$target/$profile/ferrogram-desktop" "$app/Contents/MacOS/FerroGram"

# The picture of the site, with the margin that the icons of macOS have.
work="$(mktemp -d)"
trap "rm -rf \"$work\"" EXIT
mkdir "$work/icon.iconset"
sips -s format png -z 824 824 crates/ferrogram-browser/wwwroot/favicon.svg --out "$work/drawn.png" >/dev/null
sips -p 1024 1024 "$work/drawn.png" --out "$work/icon.png" >/dev/null
for size in 16 32 128 256 512; do
    sips -z $size $size "$work/icon.png" --out "$work/icon.iconset/icon_${size}x$size.png" >/dev/null
    sips -z $((size * 2)) $((size * 2)) "$work/icon.png" --out "$work/icon.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$work/icon.iconset" -o "$app/Contents/Resources/FerroGram.icns"

plist="$app/Contents/Info.plist"
cp "$source/macos/Info.plist" "$plist"
plutil -insert CFBundleExecutable -string FerroGram "$plist"
plutil -insert CFBundleIdentifier -string com.ferroui.ferrogram "$plist"
plutil -insert CFBundleIconFile -string FerroGram "$plist"
plutil -insert CFBundleShortVersionString -string "$version" "$plist"
plutil -insert CFBundleVersion -string "$version" "$plist"
codesign --force --sign - "$app"
echo "$app"
