#!/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
work=$(mktemp -d)
tool="$work/linuxdeploy.AppImage"
curl -fsSL -o "$tool" https://github.com/linuxdeploy/linuxdeploy/releases/download/1-alpha-20251107-1/linuxdeploy-x86_64.AppImage
echo "c20cd71e3a4e3b80c3483cef793cda3f4e990aca14014d23c544ca3ce1270b4d  $tool" | sha256sum -c
chmod +x "$tool"
# The UI queries the host's font aliases and LCD settings through fontconfig.
fontconfig_tool=$(command -v fc-match)
cp dist/app "$work/dggerino"
cp resources/icon.png "$work/dggerino.png"
cat > "$work/dggerino.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Dggerino
Exec=dggerino
Icon=dggerino
Categories=Network;InstantMessaging;
Terminal=false
EOF
install -Dm644 dist/LICENSE "$work/AppDir/usr/share/doc/dggerino/LICENSE"
install -Dm644 dist/THIRD-PARTY-LICENSES.txt "$work/AppDir/usr/share/doc/dggerino/THIRD-PARTY-LICENSES.txt"
# the runner has no FUSE for the tool to mount itself with
APPIMAGE_EXTRACT_AND_RUN=1 LDAI_OUTPUT="$PWD/beta/Dggerino-x86_64.AppImage" "$tool" \
    --appdir "$work/AppDir" --executable "$work/dggerino" --executable "$fontconfig_tool" \
    --desktop-file "$work/dggerino.desktop" --icon-file "$work/dggerino.png" --output appimage
