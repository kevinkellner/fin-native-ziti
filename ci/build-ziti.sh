#!/usr/bin/env bash
# Build the pinned OpenZiti C SDK (ziti-sdk-c) as a STATIC libziti.a for the webOS ARM target.
#
# FinNative links the SDK into the app binary itself (Makefile ZITI_LIB on the pkg/plxnative link
# line, plx_ziti's `link-static` cargo feature): nothing else on the television uses libziti, so a
# shared library would only add a DT_NEEDED the package would have to ship beside the binary.
# The upstream release zips' Linux-arm libziti is built against OpenSSL 3 / glibc 2.34, which webOS
# does not ship, so the library is cross-built here against the webOS NDK sysroot instead.
#
# The pin (version, upstream tarball URL, sha256) is declared once, in ci/dependencies.json
# (entry `ziti-sdk`); ci/deps.py downloads and verifies it. ziti-sdk-c's own CMake fetches its
# remaining dependencies (libuv, libsodium, TLS backend) at configure time from the pinned
# upstream sources. docs/openziti.md is the network-side setup guide.
set -euo pipefail

ROOT=$(cd "$(dirname "$0")/.." && pwd)
DEPS="$ROOT/ci/deps.py"
VERSION=$(python3 "$DEPS" get ziti-sdk version)
ARCHIVE="$(python3 "$DEPS" cache-dir)/$(python3 "$DEPS" get ziti-sdk archive)"
SOURCE="$ROOT/vendor/ziti-src"
BUILD="$ROOT/vendor/ziti-build"
PREFIX="$ROOT/vendor/ziti-prefix"

WEBOS_SDK=${WEBOS_SDK:-"$HOME/webos-ndk/arm-webos-linux-gnueabi_sdk-buildroot"}
CC="$ROOT/ci/arm-cc.py"
export WEBOS_SDK
SYSROOT="$WEBOS_SDK/arm-webos-linux-gnueabi/sysroot"
CMAKE=${CMAKE:-cmake}

fail() { echo "build-ziti: $*" >&2; exit 1; }
command -v "$CMAKE" >/dev/null 2>&1 || fail "cmake is required (brew install cmake)"
test -x "$CC" || fail "webOS NDK not found at $WEBOS_SDK (run make setup-env)"

python3 "$DEPS" fetch ziti-sdk
rm -rf "$SOURCE" "$BUILD" "$PREFIX"
mkdir -p "$SOURCE" "$BUILD"
tar -xzf "$ARCHIVE" -C "$SOURCE" --strip-components=1

# Cross toolchain file: the NDK sysroot, the project's arm-cc.py wrapper for C (it adds the
# SIGILL-critical codegen flags the Makefile uses), PIC so the archive links into the app binary,
# and static libs only — the binary must not grow a DT_NEEDED for libziti.
cat > "$BUILD/toolchain.cmake" <<EOF
set(CMAKE_SYSTEM_NAME Linux)
set(CMAKE_SYSTEM_PROCESSOR arm)
set(CMAKE_C_COMPILER "$CC")
set(CMAKE_SYSROOT "$SYSROOT")
set(CMAKE_FIND_ROOT_PATH "$SYSROOT")
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
set(BUILD_SHARED_LIBS OFF)
EOF

# Build only the static SDK target; the zitilib high-level API is what plx_ziti binds
# (rust-modules/ziti/src/sdk.rs).
# ZITI_CMAKE_ARGS (word-split on purpose) lets a caller add configure flags — the nix build
# uses it to pass -DFETCHCONTENT_SOURCE_DIR_TLSUV=<fetched source> so the sandbox needs no
# network for the tlsuv git clone, and -DCMAKE_PREFIX_PATH=<ARM prefix of libuv/libsodium/
# llhttp/protobuf-c>.
cmake -S "$SOURCE" -B "$BUILD" -DCMAKE_TOOLCHAIN_FILE="$BUILD/toolchain.cmake" \
  -DCMAKE_BUILD_TYPE=Release -DBUILD_SHARED_LIBS=OFF -DZITI_BUILD_TESTS=OFF -DZITI_BUILD_PROGRAMS=OFF \
  ${ZITI_CMAKE_ARGS:-}
cmake --build "$BUILD" --target ziti --parallel
cmake --install "$BUILD" --prefix "$PREFIX"
test -f "$PREFIX/lib/libziti.a" || fail "libziti.a was not produced at $PREFIX/lib/libziti.a"
echo "build-ziti: $PREFIX/lib/libziti.a (ziti-sdk-c $VERSION)"
