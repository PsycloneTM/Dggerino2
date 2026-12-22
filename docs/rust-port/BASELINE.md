<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# Reproducible C++ baseline (WP-006)

**Status: DONE. The pinned commit builds and passes CTest (970/970) in the `C++ baseline`
workflow.** See "Completed baseline run" at the end.

## Current source pin

The C++ reference is `PsycloneTM/dggerino` commit `5efc6db2397d7492a0987fe43e80ec2dcd89f17d`.
The `Dggerino-dgg_19_.zip` archive records that SHA, and its files are identical to the commit's
`git archive` output. Submodule SHAs are recorded below; a completed baseline build is still outstanding.

The `C++ baseline` workflow (Actions tab, run by hand) builds and tests the pinned commit and uploads
the logs. It uses `-DBUILD_APP=OFF` and a static Qt, as the C++ repository's Ubuntu test job does.
The workflow pins the container image by digest.

## Pin the source before comparing

In the user's canonical C++ checkout, record:

```sh
git rev-parse HEAD
git submodule status --recursive
git status --short
```

The working tree must be clean. Record the output with benchmark results. Initialise the exact
submodules pinned by that commit:

```sh
git submodule update --init --recursive
```

The archive used to prepare this baseline document had SHA-256:

```text
660900429853490ba55fc103ae24a2cfc6d9a277c1b010f38b4ea48032bbf12f
```

This archive hash is an input-integrity identifier, not a Git commit identifier. It must not be
substituted for `git rev-parse HEAD` in a reproducibility record.

## Configure and build (Linux)

Use a supported Linux image/toolchain from the repository's build workflow. Install the Qt 6,
Boost, OpenSSL, image-format, spellcheck and other development packages listed by
`BUILDING_ON_LINUX.md`; use the project's Ubuntu Docker image where required by that guide.

```sh
cmake -S . -B build-baseline \
  -DBUILD_TESTS=ON \
  -DBUILD_BENCHMARKS=OFF \
  -DCHATTERINO_PLUGINS=ON \
  -DCHATTERINO_SPELLCHECK=OFF \
  -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build-baseline --parallel
ctest --test-dir build-baseline --repeat until-pass:4 --output-on-failure
```

For cross-platform baseline runs, use the exact CMake presets / workflow configuration from the
pinned C++ commit and record OS image, compiler, Qt, CMake, Conan/vcpkg and submodule versions.

Keep `CHATTERINO_PLUGINS=ON`. At the pinned commit, `tests/CMakeLists.txt` always compiles the Lua
plugin tests, so `chatterino-test` does not build with plugins off.

## Current environment probe

A configure attempt was made against the supplied source archive using the command above.
CMake detected GCC 14.2.0 and CMake 3.31.6, then stopped at `find_package(Qt6)` because neither
`Qt6Config.cmake` nor `qt6-config.cmake` is installed. Submodule content was also absent. No C++
binary or test suite was produced.

## Required baseline record

Before closing WP-006, append a record containing the C++ commit SHA, recursive submodule SHAs,
OS/container image digest, compiler version, Qt version, CMake version, configure command,
build result and CTest result. Keep build/test logs as CI artifacts. Differential Rust/C++ tests
must reference this immutable source identity.

## Partial run, 2026-12-21 (Ubuntu 24.04, x86_64, 1 core)

- Clean clone of the pinned commit with `git submodule update --init --recursive`.
- Ubuntu's Qt 6.4.2 fails: `moc` reports a parse error in `<concept>` on
  `src/controllers/highlights/ConfigureDialog.hpp`.
- Configure succeeded with conda-forge Qt 6.12.1, GCC 14.4.0, Boost 1.93.0, OpenSSL 3.6.5 and CMake 4.5.1.
- Differences from the recipe above: `-DBUILD_WITH_LIBNOTIFY=OFF` (no conda-forge package),
  `-DCMAKE_PREFIX_PATH=$CONDA_PREFIX`, and `-O0 -g0 -DNDEBUG` for C and C++ to save time.
- No compile errors in the part that was built. The build was not finished and CTest was not run.

Submodules:

```text
bcb1fc68616e9645ca5acea2992412606373ab04 cmake/sanitizers-cmake
8f655d1b5306cbe7d1707c1bd55fcc9da01f495c lib/WinToast
a448a3915ddac716ce76e4b8cbf0e7f4153ed1e2 lib/certify
622f7c263958f92ee33428599317b061dde278c3 lib/expected-lite
52eb8108c5bdec04579160ae17225d66034bd723 lib/googletest
7420f47c17454de49dd617e35626704d09dbc757 lib/kimageformats
9dc0de7c91d362abc431f680dd94e81eadf41622 lib/libcommuni
1ab3208a1fceb12fca8f24ba57d6e13c5bff15e3 lib/lua/src
8b69251a96d755dc9364fdf31c0f4056efdad365 lib/magic_enum
877ea4a7c2601c7b0f2a44e83dfac42e6470fea6 lib/miniaudio
24b5e7a8b27f42fa16b96fc70aade9106cf7102f lib/rapidjson
ba96d0b1161f540656efdaed035b3c062b60e006 lib/rapidjson/thirdparty/gtest
a3103cdf29f66da243c150b0962a3c20e7d059eb lib/serialize
52eb8108c5bdec04579160ae17225d66034bd723 lib/serialize/external/googletest
24b5e7a8b27f42fa16b96fc70aade9106cf7102f lib/serialize/external/rapidjson
ba96d0b1161f540656efdaed035b3c062b60e006 lib/serialize/external/rapidjson/thirdparty/gtest
ddf880fd64e987c6bc71d45e394a96c322c1732d lib/settings
52eb8108c5bdec04579160ae17225d66034bd723 lib/settings/external/googletest
24b5e7a8b27f42fa16b96fc70aade9106cf7102f lib/settings/external/rapidjson
ba96d0b1161f540656efdaed035b3c062b60e006 lib/settings/external/rapidjson/thirdparty/gtest
a3103cdf29f66da243c150b0962a3c20e7d059eb lib/settings/external/serialize
52eb8108c5bdec04579160ae17225d66034bd723 lib/settings/external/serialize/external/googletest
24b5e7a8b27f42fa16b96fc70aade9106cf7102f lib/settings/external/serialize/external/rapidjson
ba96d0b1161f540656efdaed035b3c062b60e006 lib/settings/external/serialize/external/rapidjson/thirdparty/gtest
d5fdf0e823a6cd3153e5982ec9aa40f737f59b21 lib/settings/external/signals
52eb8108c5bdec04579160ae17225d66034bd723 lib/settings/external/signals/external/googletest
d5fdf0e823a6cd3153e5982ec9aa40f737f59b21 lib/signals
52eb8108c5bdec04579160ae17225d66034bd723 lib/signals/external/googletest
2b0d2fe8ba0074e16b499940c4f3126b9c7d3471 lib/sol2
179a6b921ccd6179b5b04dce812a89f71a51b4df lib/twitch-eventsub-ws/lib/date
123913715afeb8a437e6388b4473fcc4753e1c9a lib/twitch-eventsub-ws/lib/fmt
3d5061fb537b111f7b1f5bc249dbe16f53c1329b tools/crash-handler
e5040b878718f5c004d0ecfe1747642c72ddcd39 tools/crash-handler/lib/crashpad
9719c1e1e676814c456b55f5f070eabad6709d31 tools/crash-handler/lib/crashpad/third_party/lss/lss
5d060033dbe1595f612a2f506b7988c8d513d32e tools/crash-handler/lib/crashpad/third_party/mini_chromium/mini_chromium
fef58692c1d7bec94c4ed3d030a45a1832a9615d tools/crash-handler/lib/crashpad/third_party/zlib/zlib
bd30c39d61a803def75d0b756f7cff3591655f91 tools/crash-handler/lib/googletest
7d87efb4a3dddbbe8caa9ca14eff05ede1102ab8 tools/crash-handler/lib/magic_enum
```

## Completed baseline run, 2026-12-21 (GitHub Actions)

| Item | Value |
| --- | --- |
| C++ commit | `5efc6db2397d7492a0987fe43e80ec2dcd89f17d` |
| Submodules | Same SHAs as listed above |
| Container image | `ghcr.io/chatterino/chatterino2-build-ubuntu-26.04:latest` |
| Image digest | `sha256:d016195d9be109539758aa4ce2a6c1813807e8d5d893586b46ef5da82444bf37` |
| OS | Ubuntu 26.04 LTS |
| Compiler | GCC 15.2.0 |
| Qt | 6.11.1 (static) |
| CMake | 4.3.2 |
| Build | Succeeded, `RelWithDebInfo` |
| CTest | 970 of 970 passed, no retries, 48.08 s |

Configure command:

```sh
cmake -S . -B build-baseline \
  -DBUILD_TESTS=ON \
  -DBUILD_BENCHMARKS=OFF \
  -DBUILD_APP=OFF \
  -DCHATTERINO_PLUGINS=ON \
  -DCHATTERINO_SPELLCHECK=OFF \
  -DCHATTERINO_STATIC_QT_BUILD=ON \
  -DCMAKE_PREFIX_PATH="$Qt6_DIR/lib/cmake" \
  -DCMAKE_BUILD_TYPE=RelWithDebInfo
```
