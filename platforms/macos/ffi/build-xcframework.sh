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
  --library "${BINDGEN_LIB}" \
  --language swift \
  --out-dir "${BINDGEN_OUT}"

# The protocol models derive their records in `aeron-protocols`, so bindgen writes one Swift file,
# header and modulemap per crate. Two fixes to the Swift:
#
# 1. Opt generated UniFFI declarations out of Swift 6.2 default MainActor isolation
#    so FFI calls run safely off the main thread without actor-isolation warnings.
# 2. Give each model its `Core` name. UniFFI 0.28 can't rename an exported type, and the models'
#    own names (`MenuBarStat`, `AccessoryButtonAction`, ...) belong to the app's Swift types.
python3 - "${BINDGEN_OUT}/aeron_protocols.swift" "${BINDGEN_OUT}/aeron_ffi.swift" <<'PY'
import re
import sys

protocols_path, ffi_path = sys.argv[1], sys.argv[2]

# Swift names that aren't just `Core` + the Rust name.
SWIFT_NAMES = {
    "AccessoryButtonAction": "CoreButtonAction",
    "MxThumbwheelAction": "CoreThumbwheelAction",
    "MxWheelMode": "CoreWheelMode",
}

decl_re = re.compile(
    r"^(?:(?:public|open|private|fileprivate|internal)\s+)?(?:final\s+)?(?:struct|enum|class|protocol|extension|func|let)\b"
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
            elif not line.startswith("nonisolated ") and decl_re.match(line):
                line = "nonisolated " + line

        # Strip line comments and quoted strings for accurate brace depth tracking.
        code = re.sub(r"//.*", "", line)
        code = re.sub(r'"(?:\\.|[^"\\])*"', "", code)
        depth += code.count("{") - code.count("}")
        if depth < 0:
            depth = 0
        out.append(line)
    return out


def read(path):
    with open(path, "r", encoding="utf-8") as f:
        return f.readlines()


sources = {path: read(path) for path in (protocols_path, ffi_path)}

# Every record and enum the protocols crate exports, by its Rust name.
models = re.findall(r"^public (?:struct|enum) (?!FfiConverter)(\w+)", "".join(sources[protocols_path]), re.M)
if not models:
    sys.exit("no model types found in " + protocols_path)
renames = {name: SWIFT_NAMES.get(name, "Core" + name) for name in models}
name_re = re.compile(r"\b(" + "|".join(map(re.escape, models)) + r")\b")


def renamed(line):
    # Doc comments keep the Rust names. A comment's last line can end in code (`*/field: Type`).
    start = line.lstrip()
    if start.startswith("*/"):
        comment, code = line.split("*/", 1)
        return comment + "*/" + renamed(code)
    if start.startswith(("//", "/*", "*")):
        return line
    return name_re.sub(lambda m: renames[m.group(1)], line)


for path, lines in sources.items():
    lines = [renamed(line) for line in lines]
    with open(path, "w", encoding="utf-8") as f:
        f.writelines(nonisolated(lines))
PY

cp "${BINDGEN_OUT}/aeron_ffiFFI.h" "${BINDGEN_OUT}/aeron_protocolsFFI.h" "${INCLUDE_DIR}/"
# One C module for both headers (`core/protocols/uniffi.toml` points the models' Swift at it).
cat > "${INCLUDE_DIR}/module.modulemap" <<'MODULEMAP'
module aeron_ffiFFI {
    header "aeron_ffiFFI.h"
    header "aeron_protocolsFFI.h"
    export *
}
MODULEMAP

cp "${BINDGEN_OUT}/aeron_ffi.swift" "${BINDGEN_OUT}/aeron_protocols.swift" "${SPM_SOURCES_DIR}/"
cp "${BINDGEN_OUT}/aeron_ffi.swift" "${XCODE_GENERATED_DIR}/AeronCoreFFI.swift"
cp "${BINDGEN_OUT}/aeron_protocols.swift" "${XCODE_GENERATED_DIR}/AeronCoreModels.swift"

echo "==> Packaging AeronCoreFFI.xcframework..."
xcodebuild -create-xcframework \
  -library "${BUILD_DIR}/libaeron_ffi.a" \
  -headers "${INCLUDE_DIR}" \
  -output "${XCFRAMEWORK_OUT}"

popd >/dev/null

echo "==> Done!"
echo "    Static lib:   ${BUILD_DIR}/libaeron_ffi.a"
echo "    XCFramework:  ${XCFRAMEWORK_OUT}"
echo "    Swift source: ${XCODE_GENERATED_DIR}/AeronCoreFFI.swift, AeronCoreModels.swift"
