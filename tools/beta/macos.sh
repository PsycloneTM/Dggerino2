#!/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
version=${1:?missing beta version}
root=$(mktemp -d)
chmod 755 "$root"
contents="$root/Dggerino Beta.app/Contents"
mkdir -p "$contents/MacOS" "$contents/Resources" beta
install -m 755 dist/app "$contents/MacOS/dggerino-beta"
cp dist/LICENSE dist/THIRD-PARTY-LICENSES.txt "$contents/Resources/"
cat > "$contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.psyclonetm.dggerino.beta</string>
<key>CFBundleExecutable</key><string>dggerino-beta</string>
<key>CFBundleName</key><string>Dggerino Beta</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>LSMinimumSystemVersion</key><string>13.0</string>
<key>NSHighResolutionCapable</key><true/>
</dict></plist>
EOF
plutil -lint "$contents/Info.plist"
codesign --force --sign - "$root/Dggerino Beta.app"
ln -s /Applications "$root/Applications"
hdiutil create -volname "Dggerino Beta" -srcfolder "$root" -ov -format UDZO \
    beta/Dggerino-macOS-13.0-universal.dmg
