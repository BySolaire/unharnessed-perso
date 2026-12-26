#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")"
# Ad-hoc signature, no upload: scripts/publier.sh signs and publishes.
if [[ ${UH_PUBLIC_RELEASE:-0} != 0 || ${UH_UPDATER:-0} != 0 ]]; then
  echo "La version Perso est réservée à un usage local." >&2
  exit 1
fi
cargo build --locked --release --target-dir target ${UH_FEATURES:+--features "$UH_FEATURES"}
version=$(sed -n 's/^version *= *"\([0-9.]*\)"$/\1/p' Cargo.toml)
[[ $version =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]
# Keep each release self-contained; never move the previous version's bundle.
out="dist/$version"
[[ ! -L $out ]]
mkdir -p "$out"
work=$(mktemp -d "$out/.pack.XXXXXX")
trap 'rm -rf -- "$work"' EXIT
arch=$(lipo -archs target/release/atelier-perso | tr ' ' '-')
app="$work/Unharnessed Perso.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/atelier-perso "$app/Contents/MacOS/Unharnessed Perso.next"
mv -f "$app/Contents/MacOS/Unharnessed Perso.next" "$app/Contents/MacOS/Unharnessed Perso"
cp LICENSE LICENSE-GPUI assets/LICENSE-Alacritty assets/LICENSE-Icons assets/LICENSE-Lunicons assets/LICENSE-Similar assets/LICENSE-uv assets/OFL.txt assets/LICENSE-Unharnessed "$app/Contents/Resources/"
# The CLI and uv, so that nothing else has to be installed.
bash scripts/engine.sh "$app/Contents/Resources/engine"
iconset=target/AppIcon.iconset
mkdir -p "$iconset"
for n in 16 32 128 256 512; do
  sips -z "$n" "$n" assets/AppIcon.png --out "$iconset/icon_${n}x${n}.png" >/dev/null
  sips -z "$((2*n))" "$((2*n))" assets/AppIcon.png --out "$iconset/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"
cat > "$app/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIconFile</key><string>AppIcon</string>
<key>CFBundleName</key><string>Unharnessed Perso</string>
<key>CFBundleExecutable</key><string>Unharnessed Perso</string>
<key>CFBundleIdentifier</key><string>local.unharnessed.desktop.perso</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>39</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>CFBundleDevelopmentRegion</key><string>fr</string>
<key>LSApplicationCategoryType</key><string>public.app-category.developer-tools</string>
<key>NSHighResolutionCapable</key><true/>
<key>NSMicrophoneUsageDescription</key><string>Pour dicter un message au lieu de l’écrire.</string>
<key>NSSpeechRecognitionUsageDescription</key><string>Pour transformer ta voix en texte dans la zone de rédaction.</string>
</dict></plist>
EOF
plist="$app/Contents/Info.plist"
plutil -lint "$plist"
codesign -fs - "$app"
codesign --verify --deep --strict "$app"
name="Unharnessed-Perso-$version-macos-$arch"
ditto -c -k --norsrc --keepParent "$app" "$work/$name.zip"
mkdir "$work/image"
ditto "$app" "$work/image/Unharnessed Perso.app"
ln -s /Applications "$work/image/Applications"
if [[ -z ${UH_NO_DMG:-} ]]; then
hdiutil create -quiet -volname "Unharnessed Perso" -srcfolder "$work/image" -fs HFS+ -format UDZO "$work/$name.dmg"
hdiutil verify -quiet "$work/$name.dmg"
fi
(cd "$work" && for f in "$name".zip "$name".dmg; do [[ -e $f ]] || continue; shasum -a 256 "$f" > "$f.sha256"; shasum -a 256 -c "$f.sha256"; done)
dest="$out/Unharnessed Perso.app"
if [[ -e $dest ]]; then
  if /usr/sbin/lsof -t "$dest/Contents/MacOS/Unharnessed Perso" >/dev/null 2>&1; then
    echo "Ferme d’abord l’application en cours : $dest" >&2
    exit 1
  fi
  [[ ! -L $dest && -f "$dest/Contents/Info.plist" && $(plutil -extract CFBundleIdentifier raw "$dest/Contents/Info.plist") == local.unharnessed.desktop.perso ]]
  mv "$dest" "$work/previous.app"
fi
if ! mv "$app" "$dest"; then
  if [[ -d "$work/previous.app" ]]; then mv "$work/previous.app" "$dest" || trap - EXIT; fi
  exit 1
fi
mv -f "$work/$name."* "$out/"
