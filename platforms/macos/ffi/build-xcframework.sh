#!/usr/bin/env bash
set -euo pipefail

# Builds the Rust `aeron-ffi` UniFFI static library + Swift bindings + XCFramework
# so the native macOS SwiftUI app (`AeronTools.xcodeproj`) shares the exact same
# `AeronCore` engine as the Windows & Linux/SteamOS Tauri app.
#
# Usage:
#   ./platforms/macos/ffi/build-xcframework.sh              # host arch, release (local dev, CI and arm64 releases)
#   ./platforms/macos/ffi/build-xcframework.sh --universal  # arm64 + x86_64 universal (local only)

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/../../.." && pwd)"

# Match AeronTools.xcodeproj MACOSX_DEPLOYMENT_TARGET so Rust & C objects (e.g. hidapi)
# link cleanly without macOS deployment target mismatch warnings.
export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-14.0}"

UNIVERSAL=false
PROFILE="release"

for arg in "$@"; do
  case "$arg" in
    --universal) UNIVERSAL=true ;;
    --debug) PROFILE="debug" ;;
    --release) PROFILE="release" ;;
    *)
      echo "Unknown option: $arg" >&2
      echo "Usage: $0 [--universal] [--debug|--release]" >&2
      exit 1
      ;;
  esac
done

CARGO_PROFILE_FLAG=()
if [[ "$PROFILE" == "release" ]]; then
  CARGO_PROFILE_FLAG=(--release)
fi

HOST_ARCH="$(uname -m)"
if [[ "$HOST_ARCH" == "arm64" ]]; then
  HOST_TARGET="aarch64-apple-darwin"
else
  HOST_TARGET="x86_64-apple-darwin"
fi

BUILD_DIR="${SCRIPT_DIR}/build/macos"
INCLUDE_DIR="${BUILD_DIR}/include"
BINDGEN_OUT="${BUILD_DIR}/bindgen"
XCFRAMEWORK_OUT="${SCRIPT_DIR}/AeronCoreFFI.xcframework"
SPM_SOURCES_DIR="${SCRIPT_DIR}/AeronCoreKit/Sources/AeronCoreKit"
XCODE_GENERATED_DIR="${REPO_ROOT}/platforms/macos/app/Generated"

rm -rf "${BUILD_DIR}" "${XCFRAMEWORK_OUT}"
mkdir -p "${INCLUDE_DIR}" "${BINDGEN_OUT}" "${SPM_SOURCES_DIR}" "${XCODE_GENERATED_DIR}"

pushd "${REPO_ROOT}" >/dev/null

if [[ "$UNIVERSAL" == true ]]; then
  echo "==> Building aeron-ffi (universal: aarch64-apple-darwin + x86_64-apple-darwin, ${PROFILE}, macOS ${MACOSX_DEPLOYMENT_TARGET})..."
  cargo build -p aeron-ffi --lib ${CARGO_PROFILE_FLAG+"${CARGO_PROFILE_FLAG[@]}"} --target aarch64-apple-darwin
  cargo build -p aeron-ffi --lib ${CARGO_PROFILE_FLAG+"${CARGO_PROFILE_FLAG[@]}"} --target x86_64-apple-darwin

  ARM_LIB="${REPO_ROOT}/target/aarch64-apple-darwin/${PROFILE}/libaeron_ffi.a"
  X86_LIB="${REPO_ROOT}/target/x86_64-apple-darwin/${PROFILE}/libaeron_ffi.a"
  lipo -create "${ARM_LIB}" "${X86_LIB}" -output "${BUILD_DIR}/libaeron_ffi.a"
  BINDGEN_LIB="${REPO_ROOT}/target/${HOST_TARGET}/${PROFILE}/libaeron_ffi.a"
else
  echo "==> Building aeron-ffi (${HOST_TARGET}, ${PROFILE}, macOS ${MACOSX_DEPLOYMENT_TARGET})..."
  cargo build -p aeron-ffi --lib ${CARGO_PROFILE_FLAG+"${CARGO_PROFILE_FLAG[@]}"} --target "${HOST_TARGET}"
  BINDGEN_LIB="${REPO_ROOT}/target/${HOST_TARGET}/${PROFILE}/libaeron_ffi.a"
  cp "${BINDGEN_LIB}" "${BUILD_DIR}/libaeron_ffi.a"
fi

echo "==> Generating Swift bindings via uniffi-bindgen..."
cargo run -p aeron-ffi --bin uniffi-bindgen -- \
  generate \
  "${BINDGEN_LIB}" \
  --language swift \
  --out-dir "${BINDGEN_OUT}"

# Three crates export types (`aeron-ffi`, and `aeron-protocols` and `aeron-platform` for the models
# and display policy types they derive), so bindgen writes one Swift file and header per crate.
# The types already carry their `Core…` Swift names, from `uniffi(name = …)` in Rust.
#
# Opt the generated declarations out of Swift 6.2 default MainActor isolation, so FFI calls run
# off the main thread without actor-isolation errors. UniFFI has no setting for this.
python3 - "${BINDGEN_OUT}"/aeron_{ffi,protocols,platform}.swift <<'PY'
import re
import sys

# A top-level declaration, after any attributes (`@Sendable public func …`).
decl_re = re.compile(
    r"^((?:@\w+\s+)*)((?:(?:public|open|private|fileprivate|internal)\s+)?(?:final\s+)?(?:struct|enum|class|protocol|extension|func|let)\b)"
)


def nonisolated(lines):
    depth = 0
    out = []
    for line in lines:
        if depth == 0:
            if line.startswith("private var initializationResult:"):
                line = line.replace(
                    "private var initializationResult:",
                    "nonisolated private let initializationResult:",
                    1,
                )
            elif not line.startswith("nonisolated "):
                line = decl_re.sub(r"\1nonisolated \2", line, count=1)

        # Strip line comments and quoted strings for accurate brace depth tracking.
        code = re.sub(r"//.*", "", line)
        code = re.sub(r'"(?:\\.|[^"\\])*"', "", code)
        depth += code.count("{") - code.count("}")
        if depth < 0:
            depth = 0
        out.append(line)
    return out


for path in sys.argv[1:]:
    with open(path, "r", encoding="utf-8") as f:
        lines = f.readlines()
    with open(path, "w", encoding="utf-8") as f:
        f.writelines(nonisolated(lines))
PY

cp "${BINDGEN_OUT}"/aeron_{ffi,protocols,platform}FFI.h "${INCLUDE_DIR}/"
# One C module for every header (the `uniffi.toml` in `core/protocols` and `core/engine` points
# those crates' Swift at it).
cat > "${INCLUDE_DIR}/module.modulemap" <<'MODULEMAP'
module aeron_ffiFFI {
    header "aeron_ffiFFI.h"
    header "aeron_protocolsFFI.h"
    header "aeron_platformFFI.h"
    export *
}
MODULEMAP

cp "${BINDGEN_OUT}"/aeron_{ffi,protocols,platform}.swift "${SPM_SOURCES_DIR}/"
cp "${BINDGEN_OUT}/aeron_ffi.swift" "${XCODE_GENERATED_DIR}/AeronCoreFFI.swift"
cp "${BINDGEN_OUT}/aeron_protocols.swift" "${XCODE_GENERATED_DIR}/AeronCoreModels.swift"
cp "${BINDGEN_OUT}/aeron_platform.swift" "${XCODE_GENERATED_DIR}/AeronCorePolicy.swift"

echo "==> Packaging AeronCoreFFI.xcframework..."
xcodebuild -create-xcframework \
  -library "${BUILD_DIR}/libaeron_ffi.a" \
  -headers "${INCLUDE_DIR}" \
  -output "${XCFRAMEWORK_OUT}"

popd >/dev/null

echo "==> Done!"
echo "    Static lib:   ${BUILD_DIR}/libaeron_ffi.a"
echo "    XCFramework:  ${XCFRAMEWORK_OUT}"
echo "    Swift source: ${XCODE_GENERATED_DIR}/AeronCoreFFI.swift, AeronCoreModels.swift, AeronCorePolicy.swift"
