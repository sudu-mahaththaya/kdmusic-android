#!/bin/sh
# Build a fully-Rust Android APK for KD Music (sub-project of ytm-rs).
# No Gradle, no Java/Kotlin source: cargo-ndk not needed either — the NDK's
# clang is wired into cargo directly, then aapt2 + apksigner package/sign.
#
# Prereqs (script checks and tells you exactly what's missing):
#   rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
#   Android SDK platform-tools/platforms;android-35/build-tools;35.0.0 + an NDK
#   A JDK (only for keytool/apksigner when signing the debug APK)
# Env overrides: ANDROID_HOME (default ~/android-sdk), JAVA_HOME, NDK_DIR,
#                ABIS (default "aarch64-linux-android armv7-linux-androideabi x86_64-linux-android")
set -eu
cd "$(dirname "$0")"

ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
if [ -z "${JAVA_HOME:-}" ] && [ -x "$HOME/tools/jdk17/bin/java" ]; then
    JAVA_HOME="$HOME/tools/jdk17"
fi
if [ -n "${JAVA_HOME:-}" ]; then
    export JAVA_HOME
    PATH="$JAVA_HOME/bin:$PATH"; export PATH
fi
export ANDROID_HOME
NDK_DIR="${NDK_DIR:-$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -1)}"
BT="$(ls -d "$ANDROID_HOME"/build-tools/* 2>/dev/null | sort -V | tail -1)"
PLAT_JAR="$(ls -d "$ANDROID_HOME"/platforms/*/android.jar 2>/dev/null | sort -V | tail -1)"
ABIS="${ABIS:-aarch64-linux-android armv7-linux-androideabi x86_64-linux-android}"

die() { echo "error: $*" >&2; exit 1; }
[ -n "$NDK_DIR" ] && [ -d "$NDK_DIR" ] || die "no NDK under $ANDROID_HOME/ndk — install one: sdkmanager \"ndk;27.2.11711439\""
[ -n "$BT" ] || die "no build-tools under $ANDROID_HOME/build-tools — sdkmanager \"build-tools;35.0.0\""
[ -n "$PLAT_JAR" ] || die "no platform android.jar — sdkmanager \"platforms;android-35\""
command -v rustup >/dev/null || die "rustup not found"
PREBUILT="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64"
[ -d "$PREBUILT" ] || PREBUILT="$NDK_DIR/toolchains/llvm/prebuilt/darwin-x86_64"
[ -d "$PREBUILT" ] || die "NDK llvm prebuilt dir not found under $NDK_DIR/toolchains"
# The NDK clang wrappers shell out to clang-18 by bare name, so its bin dir
# must be on PATH (cargo-ndk does this for you; we do it by hand).
export PATH="$PREBUILT/bin:$PATH"

for abi in $ABIS; do
    rustup target add "$abi" >/dev/null 2>&1 || true
    case "$abi" in
        aarch64-linux-android)   clang="aarch64-linux-android35-clang";  apk_abi="arm64-v8a" ;;
        armv7-linux-androideabi) clang="armv7a-linux-androideabi35-clang"; apk_abi="armeabi-v7a" ;;
        x86_64-linux-android)    clang="x86_64-linux-android35-clang";   apk_abi="x86_64" ;;
        *) die "unknown ABI target $abi" ;;
    esac
    echo "== building $abi ($apk_abi)"
    upper=$(printf %s "$abi" | tr '[:lower:]' '[:upper:]' | tr '-' '_')
    linker_env="CARGO_TARGET_${upper}_LINKER"
    env CC="$PREBUILT/bin/$clang" CXX="$PREBUILT/bin/${clang%clang}clang++" \
        AR="$PREBUILT/bin/llvm-ar" RANLIB="$PREBUILT/bin/llvm-ranlib" \
        "$linker_env=$PREBUILT/bin/$clang" \
        cargo build --release --locked --target "$abi" --lib
    mkdir -p "dist/apk/lib/$apk_abi"
    cp "target/$abi/release/libytmusic.so" "dist/apk/lib/$apk_abi/libytmusic.so"
done

echo "== packaging APK"
rm -f dist/ytmusic-android-unsigned.apk
# Stub classes.dex: the app is 100% native and never loads it, but some OEM
# installers (e.g. Samsung One UI) and newer Android parsers reject dex-less
# APKs. Generated here at build time only — no Java/Kotlin source is shipped.
if [ -x "$BT/d8" ] && [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/javac" ]; then
    mkdir -p dist/stub/src/com/kdmusic/ytmusic dist/stub/classes
    cat > dist/stub/src/com/kdmusic/ytmusic/Stub.java <<'JAVA'
package com.kdmusic.ytmusic;
/** Build-generated placeholder present only so the APK carries a dex.
 *  The app itself is 100% Rust/native; this class is never loaded. */
public final class Stub { private Stub() {} }
JAVA
    "$JAVA_HOME/bin/javac" -d dist/stub/classes dist/stub/src/com/kdmusic/ytmusic/Stub.java
    (cd dist/stub/classes && "$JAVA_HOME/bin/jar" cf ../stub.jar .)
    "$BT/d8" --lib "$PLAT_JAR" --output dist/stub dist/stub/stub.jar >/dev/null 2>&1 || true
fi
# Link the manifest alone, then add the .so files STORED (uncompressed) —
# how Android loads native libs from the APK without extraction. They must
# be PAGE-aligned (16KB covers both 4KB and 16KB-page devices): with
# extractNativeLibs=false + targetSdk 35, merely 4-byte-aligned libs make
# the installer reject the APK ("App not installed" on Samsung One UI).
"$BT/aapt2" link -I "$PLAT_JAR" --manifest AndroidManifest.xml \
    --min-sdk-version 26 --target-sdk-version 35 \
    -o dist/ytmusic-android-unsigned.apk
python3 - <<'PY'
import os, zipfile
with zipfile.ZipFile("dist/ytmusic-android-unsigned.apk", "a", zipfile.ZIP_STORED) as z:
    for root, _dirs, files in os.walk("dist/apk/lib"):
        for f in files:
            full = os.path.join(root, f)
            z.write(full, os.path.relpath(full, "dist/apk"))
    if os.path.exists("dist/stub/classes.dex"):
        z.write("dist/stub/classes.dex", "classes.dex", compress_type=zipfile.ZIP_DEFLATED)
PY
"$BT/zipalign" -f -P 16 4 dist/ytmusic-android-unsigned.apk dist/ytmusic-android-aligned.apk
"$BT/zipalign" -c -P 16 4 dist/ytmusic-android-aligned.apk && echo "page alignment OK"

echo "== signing (debug key)"
mkdir -p dist/keys
KS=dist/keys/debug.keystore
[ -f "$KS" ] || "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$KS" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US" >/dev/null 2>&1
"$BT/apksigner" sign --ks "$KS" --ks-pass pass:android --key-pass pass:android \
    --out dist/ytmusic-android.apk dist/ytmusic-android-aligned.apk
"$BT/apksigner" verify dist/ytmusic-android.apk && echo "signature OK"

echo "== done: dist/ytmusic-android.apk"
"$BT/aapt2" dump badging dist/ytmusic-android.apk 2>/dev/null | head -5 || true
sha256sum dist/ytmusic-android.apk 2>/dev/null || shasum -a 256 dist/ytmusic-android.apk
echo "install: adb install -r dist/ytmusic-android.apk"
