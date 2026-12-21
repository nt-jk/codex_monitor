#!/usr/bin/env bash
# Run from build.sh. Only replace the files we generate, never remove a whole user bundle.
set -euo pipefail

metadata=$(cargo metadata --locked --no-deps --format-version 1)
release="$(plutil -extract target_directory raw -o - - <<<"$metadata")/release"
version=$(plutil -extract packages.0.version raw -o - - <<<"$metadata")
bundle="$release/Codex Monitor.app"
contents="$bundle/Contents"
for path in "$bundle" "$contents" "$contents/MacOS" "$contents/Resources" "$contents/_CodeSignature"; do
    if [[ -L $path ]]; then echo "Refusing a symbolic link at $path" >&2; exit 1; fi
done
outputs=(Info.plist MacOS/codex-monitor-app Resources/Monitor.icns _CodeSignature/CodeResources)
if [[ ${1-} == clean ]]; then
    for output in "${outputs[@]}"; do rm -f "$contents/$output"; done
    rmdir "$contents"/{MacOS,Resources,_CodeSignature} "$contents" "$bundle" 2>/dev/null || true
    exit 0
fi

# Build and sign a new copy so rebuilding does not truncate a running app's executable.
stage=$(mktemp -d "$release/.monitor-build.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/Codex Monitor.app"
icons="$stage/Monitor.iconset"
mkdir -p "$app/Contents/"{MacOS,Resources} "$icons"
cp "$release/codex-monitor-app" "$app/Contents/MacOS/"
cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleIdentifier</key><string>io.github.nt-jk.codex-monitor</string>
  <key>CFBundleName</key><string>Codex Monitor</string>
  <key>CFBundleDisplayName</key><string>Codex Monitor</string>
  <key>CFBundleExecutable</key><string>codex-monitor-app</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>Monitor.icns</string>
  <key>CFBundleShortVersionString</key><string>$version</string>
  <key>CFBundleVersion</key><string>$version</string>
  <key>NSHighResolutionCapable</key><true/>
</dict>
</plist>
PLIST
for size in 16 32 128 256 512; do
    for scale in 1 2; do
        px=$((size * scale))
        suffix=''
        if (( scale == 2 )); then suffix=@2x; fi
        sips -s format png -z "$px" "$px" ui/assets/mark.svg \
            --out "$icons/icon_${size}x${size}${suffix}.png" >/dev/null
    done
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Monitor.icns"
codesign --force --sign - --timestamp=none "$app"
codesign --verify --strict "$app"
mkdir -p "$contents"/{MacOS,Resources,_CodeSignature}
for output in "${outputs[@]}"; do
    mv -fh "$app/Contents/$output" "$contents/$output"
done
codesign --verify --strict "$bundle"
printf 'Desktop app: %s\n' "$bundle"
