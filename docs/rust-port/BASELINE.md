<!--
SPDX-FileCopyrightText: 2026 Contributors to Chatterino <https://chatterino.com>
SPDX-License-Identifier: MIT
-->
# Reproducible C++ baseline (WP-006)

**Status: recipe documented; baseline build NOT RUN.** The supplied C++ source archive has no
Git metadata, and its `lib/` submodule directories are empty. This environment also lacks the
Qt 6 development SDK. A successful build cannot be claimed from that archive.

## Current source pin

The C++ reference is `PsycloneTM/dggerino` commit `5efc6db2397d7492a0987fe43e80ec2dcd89f17d`.
The `Dggerino-dgg_19_.zip` archive records that SHA, and its files are identical to the commit's
`git archive` output. Submodule SHAs and a baseline build are still outstanding.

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
  -DCHATTERINO_PLUGINS=OFF \
  -DCHATTERINO_SPELLCHECK=OFF \
  -DCMAKE_BUILD_TYPE=RelWithDebInfo
cmake --build build-baseline --parallel
ctest --test-dir build-baseline --output-on-failure
```

For cross-platform baseline runs, use the exact CMake presets / workflow configuration from the
pinned C++ commit and record OS image, compiler, Qt, CMake, Conan/vcpkg and submodule versions.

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
