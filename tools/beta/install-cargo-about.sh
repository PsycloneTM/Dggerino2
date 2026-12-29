#!/usr/bin/env bash
# SPDX-License-Identifier: MIT
set -euo pipefail

# SHA-256 of the release archives published by EmbarkStudios/cargo-about.
version=0.9.3
from_source() {
    cargo install cargo-about --version "$version" --locked --features cli
}

exe=cargo-about
case "$RUNNER_OS-$RUNNER_ARCH" in
    Linux-X64)
        target=x86_64-unknown-linux-musl
        digest=3ad1e94ea1e63d69d1961f4fb15ccbbe9575d906111f96d2cb4dce6df48f71b4 ;;
    macOS-ARM64)
        target=aarch64-apple-darwin
        digest=45520df8680978a6e7c4023ace0e3f311c73efc208cd68e5a7f4ed4822fa0349 ;;
    Windows-X64)
        target=x86_64-pc-windows-msvc
        exe=cargo-about.exe
        digest=9e2942533ef1c592c4a70bdb384cae1550a3f5fc9ae40379b6662e3d2f16fe02 ;;
    Windows-ARM64)
        target=aarch64-pc-windows-msvc
        exe=cargo-about.exe
        digest=f05a79c38eeffa45098091f6325682ef0801a1078b4e706e024585fa2bfb641b ;;
    *) from_source; exit 0 ;;
esac

name=cargo-about-$version-$target
url=https://github.com/EmbarkStudios/cargo-about/releases/download/$version/$name.tar.gz
mkdir -p "$RUNNER_TEMP/cargo-about-bin"
cd "$RUNNER_TEMP/cargo-about-bin"
if ! curl --fail --silent --show-error --location --retry 2 --max-time 30 "$url" -o about.tar.gz; then
    echo "::warning::Could not download cargo-about. Building it from source."
    from_source
    exit 0
fi
# A digest mismatch must fail the job before anything is extracted.
if command -v sha256sum >/dev/null; then
    echo "$digest  about.tar.gz" | sha256sum -c -
else
    echo "$digest  about.tar.gz" | shasum -a 256 -c -
fi
tar -xzf about.tar.gz --strip-components=1 "$name/$exe"
chmod +x "$exe"
echo "$RUNNER_TEMP/cargo-about-bin" >> "$GITHUB_PATH"
