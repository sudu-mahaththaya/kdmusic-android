#!/bin/sh
# Build KD Music for Android: Rust core (kdcore, UniFFI) + Jetpack Compose UI.
#
#   1. cargo builds libkdcore.so for each ABI (NDK clang wired directly,
#      no cargo-ndk) into android-app/app/src/main/jniLibs/
#   2. Gradle assembles the release APK (Compose UI + JNA UniFFI bindings,
#      signed with the stable debug key in dist/keys/ so updates install
#      cleanly over previous builds)
#
# Prereqs:
#   rustup target add aarch64-linux-android armv7-linux-androideabi x86_64-linux-android
#   Android SDK (platforms;android-35), an NDK, JDK 17
#   Gradle 8.9+ on PATH (or set GRADLE=/path/to/gradle)
# Env overrides: ANDROID_HOME, JAVA_HOME, NDK_DIR, GRADLE
# The old fully-Rust egui/NativeActivity build lives on in build-egui.sh.
set -eu
cd "$(dirname "$0")"

ANDROID_HOME="${ANDROID_HOME:-$HOME/android-sdk}"
JAVA_HOME="${JAVA_HOME:-$HOME/tools/jdk17}"
export JAVA_HOME ANDROID_HOME
export PATH="$JAVA_HOME/bin:$HOME/.cargo/bin:$PATH"
GRADLE="${GRADLE:-$HOME/tools/gradle-8.9/bin/gradle}"
[ -x "$GRADLE" ] || GRADLE="$(command -v gradle || true)"
[ -n "$GRADLE" ] && [ -x "$GRADLE" ] || { echo "error: gradle not found (set GRADLE=/path/to/gradle)"; exit 1; }

NDK_DIR="${NDK_DIR:-$(ls -d "$ANDROID_HOME"/ndk/* 2>/dev/null | sort -V | tail -1)}"
[ -n "$NDK_DIR" ] || { echo "error: no NDK under $ANDROID_HOME/ndk"; exit 1; }
PREBUILT="$NDK_DIR/toolchains/llvm/prebuilt/linux-x86_64"
# The NDK clang wrappers shell out to bare `clang-18` etc by name.
export PATH="$PREBUILT/bin:$PATH"

mkdir -p dist android-app/app/src/main/jniLibs/arm64-v8a \
         android-app/app/src/main/jniLibs/armeabi-v7a \
         android-app/app/src/main/jniLibs/x86_64

# 16 KB page alignment (Android 15+ devices) + symbol stripping already
# happen via the linker flags below / release profile.
export RUSTFLAGS="-C link-arg=-Wl,-z,max-page-size=16384"

for abi in aarch64-linux-android armv7-linux-androideabi x86_64-linux-android; do
    case $abi in
        aarch64*) clang=aarch64-linux-android35-clang;        out=arm64-v8a ;;
        armv7*)   clang=armv7a-linux-androideabi35-clang;     out=armeabi-v7a ;;
        x86_64*)  clang=x86_64-linux-android35-clang;         out=x86_64 ;;
    esac
    upper=$(printf %s "$abi" | tr '[:lower:]' '[:upper:]' | tr '-' '_')
    echo "== rust core: $abi"
    env CC="$PREBUILT/bin/$clang" \
        CXX="$PREBUILT/bin/${clang%clang}clang++" \
        AR="$PREBUILT/bin/llvm-ar" \
        RANLIB="$PREBUILT/bin/llvm-ranlib" \
        "CARGO_TARGET_${upper}_LINKER=$PREBUILT/bin/$clang" \
        cargo build --release --manifest-path kdcore/Cargo.toml \
            --target-dir target --lib --target "$abi"
    cp "target/$abi/release/libkdcore.so" "android-app/app/src/main/jniLibs/$out/libkdcore.so"
done

# Stable signing key (same as previous releases so `adb install -r` works).
KS=dist/keys/debug.keystore
mkdir -p dist/keys
[ -f "$KS" ] || "$JAVA_HOME/bin/keytool" -genkeypair -keystore "$KS" -storepass android -keypass android \
    -alias androiddebugkey -keyalg RSA -keysize 2048 -validity 10000 \
    -dname "CN=Android Debug,O=Android,C=US" 2>/dev/null

echo "== gradle: assembleRelease"
printf "sdk.dir=%s\n" "$ANDROID_HOME" > android-app/local.properties
"$GRADLE" -p android-app assembleRelease --console=plain

for abi in arm64-v8a armeabi-v7a x86_64; do
    cp "android-app/app/build/outputs/apk/release/app-$abi-release.apk" "dist/kdmusic-android-$abi.apk"
done
# Historic names point at the arm64 build (by far the common phone ABI).
cp dist/kdmusic-android-arm64-v8a.apk dist/kdmusic-android.apk
cp dist/kdmusic-android-arm64-v8a.apk dist/ytmusic-android.apk
echo "== done: dist/kdmusic-android-*.apk (per-ABI; kdmusic-android.apk = arm64)"
sha256sum dist/kdmusic-android-*.apk
echo "install: adb install -r dist/kdmusic-android-arm64-v8a.apk"
