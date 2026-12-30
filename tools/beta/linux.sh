#!/bin/bash
# SPDX-License-Identifier: MIT
set -euo pipefail
version=${1:?missing beta version}
arch=$(dpkg --print-architecture)
# The build machine's glibc decides the oldest system the binary starts on.
glibc=$(objdump -T dist/app | grep -o 'GLIBC_[0-9.]*' | sort -Vu | tail -n 1)
glibc=${glibc#GLIBC_}
root=$(mktemp -d)
chmod 755 "$root"
mkdir -p "$root/DEBIAN" "$root/usr/share/applications" "$root/usr/share/doc/dggerino-beta" beta
install -Dm755 dist/app "$root/usr/bin/dggerino-beta"
install -Dm644 resources/icon.png "$root/usr/share/pixmaps/dggerino-beta.png"
cp dist/LICENSE dist/THIRD-PARTY-LICENSES.txt "$root/usr/share/doc/dggerino-beta/"
cat > "$root/usr/share/applications/dggerino-beta.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Dggerino Beta
Exec=dggerino-beta
Icon=dggerino-beta
Categories=Network;Chat;
Terminal=false
EOF
cat > "$root/DEBIAN/control" <<EOF
Package: dggerino-beta
Version: $version
Architecture: $arch
Maintainer: Dggerino contributors <noreply@github.com>
Depends: libc6 (>= $glibc), libgcc-s1, libasound2t64 | libasound2, fontconfig, libfontconfig1, libfreetype6, libwayland-client0, libxcb1, libxkbcommon-x11-0, libvulkan1, ca-certificates
Description: Dggerino beta desktop client for destiny.gg chat
EOF
dpkg-deb --root-owner-group --build "$root" "beta/Dggerino-ubuntu-$(. /etc/os-release && echo "$VERSION_ID")-x86_64.deb"
