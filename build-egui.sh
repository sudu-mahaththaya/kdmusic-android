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
# classes.dex: also required by some OEM installers (dex-less APKs rejected).
# Generated here at build time only — no Java/Kotlin source is shipped and
# the app logic is 100% Rust. Two tiny framework-glue classes live here:
# KdProvider starts the playback service at process start, and
# PlaybackService owns the foreground notification + framework
# MediaSession for background/lock-screen controls. IPC with the Rust
# core is file-based (kdstate.txt out, kdcmd.txt in, app-private dir).
if [ -x "$BT/d8" ] && [ -n "${JAVA_HOME:-}" ] && [ -x "$JAVA_HOME/bin/javac" ]; then
    mkdir -p dist/stub/src/com/kdmusic/ytmusic dist/stub/classes
    cat > dist/stub/src/com/kdmusic/ytmusic/Stub.java <<'JAVA'
package com.kdmusic.ytmusic;
/** Build-generated placeholder present only so the APK carries a dex.
 *  The app itself is 100% Rust/native. */
public final class Stub { private Stub() {} }
JAVA
    cat > dist/stub/src/com/kdmusic/ytmusic/KdProvider.java <<'JAVA'
package com.kdmusic.ytmusic;
import android.content.*;
import android.database.Cursor;
import android.net.Uri;
import android.os.Build;
/** Starts the playback service when the process starts (activity launch). */
public final class KdProvider extends ContentProvider {
    @Override public boolean onCreate() {
        try {
            Intent i = new Intent(getContext(), PlaybackService.class);
            if (Build.VERSION.SDK_INT >= 26) getContext().startForegroundService(i);
            else getContext().startService(i);
        } catch (Throwable ignored) {}
        return true;
    }
    @Override public Cursor query(Uri u, String[] p, String s, String[] a, String o) { return null; }
    @Override public String getType(Uri u) { return null; }
    @Override public Uri insert(Uri u, ContentValues v) { return null; }
    @Override public int delete(Uri u, String s, String[] a) { return 0; }
    @Override public int update(Uri u, ContentValues v, String s, String[] a) { return 0; }
}
JAVA
    cat > dist/stub/src/com/kdmusic/ytmusic/PlaybackService.java <<'JAVA'
package com.kdmusic.ytmusic;
import android.app.*;
import android.content.*;
import android.content.pm.ServiceInfo;
import android.media.MediaMetadata;
import android.media.session.MediaSession;
import android.media.session.PlaybackState;
import android.os.*;
import java.io.File;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.StandardOpenOption;
import java.util.List;
/** Build-generated glue: foreground notification + framework MediaSession.
 *  Reads kdstate.txt (title/artist/state/dur/pos) written by the Rust core;
 *  writes transport commands to kdcmd.txt for it to execute. */
public final class PlaybackService extends Service {
    static final String A_TOGGLE = "com.kdmusic.ytmusic.TOGGLE";
    static final String A_NEXT = "com.kdmusic.ytmusic.NEXT";
    static final String A_PREV = "com.kdmusic.ytmusic.PREV";
    static final int NOTIF_ID = 1;
    MediaSession session;
    PowerManager.WakeLock wakeLock;
    volatile boolean running = true;

    void writeCmd(String cmd) {
        try {
            String body = System.nanoTime() + " " + cmd;
            Files.write(new File(getFilesDir(), "kdcmd.txt").toPath(), body.getBytes(StandardCharsets.UTF_8),
                StandardOpenOption.CREATE, StandardOpenOption.TRUNCATE_EXISTING, StandardOpenOption.WRITE);
        } catch (Throwable ignored) {}
    }

    PendingIntent actionIntent(String action, int requestCode) {
        Intent i = new Intent(this, PlaybackService.class).setAction(action);
        return PendingIntent.getService(this, requestCode, i,
            PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE);
    }

    Notification buildNotification(String title, String artist, boolean playing) {
        Notification.Builder b = new Notification.Builder(this, "playback")
            .setSmallIcon(playing ? android.R.drawable.ic_media_pause : android.R.drawable.ic_media_play)
            .setContentTitle(title)
            .setContentText(artist)
            .setOngoing(playing)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .addAction(android.R.drawable.ic_media_previous, "Previous", actionIntent(A_PREV, 2))
            .addAction(playing ? android.R.drawable.ic_media_pause : android.R.drawable.ic_media_play,
                playing ? "Pause" : "Play", actionIntent(A_TOGGLE, 1))
            .addAction(android.R.drawable.ic_media_next, "Next", actionIntent(A_NEXT, 3));
        b.setStyle(new Notification.MediaStyle()
            .setMediaSession(session.getSessionToken())
            .setShowActionsInCompactView(0, 1, 2));
        return b.build();
    }

    void startForegroundNow(Notification n) {
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIF_ID, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK);
        } else {
            startForeground(NOTIF_ID, n);
        }
    }

    @Override public void onCreate() {
        super.onCreate();
        NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
        nm.createNotificationChannel(new NotificationChannel("playback", "Playback", NotificationManager.IMPORTANCE_LOW));
        session = new MediaSession(this, "KD Music");
        session.setCallback(new MediaSession.Callback() {
            @Override public void onPlay() { writeCmd("toggle"); }
            @Override public void onPause() { writeCmd("toggle"); }
            @Override public void onSkipToNext() { writeCmd("next"); }
            @Override public void onSkipToPrevious() { writeCmd("prev"); }
            @Override public void onStop() { writeCmd("toggle"); }
        });
        session.setFlags(MediaSession.FLAG_HANDLES_MEDIA_BUTTONS | MediaSession.FLAG_HANDLES_TRANSPORT_CONTROLS);
        session.setActive(true);
        PowerManager pm = (PowerManager) getSystemService(POWER_SERVICE);
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "KD Music:playback");
        wakeLock.setReferenceCounted(false);
        startForegroundNow(buildNotification("KD Music", "Ready", false));
        new Thread(this::pollStateLoop).start();
    }

    void pollStateLoop() {
        String last = "";
        while (running) {
            try {
                List<String> lines = Files.readAllLines(new File(getFilesDir(), "kdstate.txt").toPath(), StandardCharsets.UTF_8);
                String raw = String.join("\n", lines);
                if (!raw.equals(last) && lines.size() >= 5) {
                    last = raw;
                    String title = lines.get(0), artist = lines.get(1), state = lines.get(2);
                    long durMs = (long) (Double.parseDouble(lines.get(3)) * 1000);
                    long posMs = (long) (Double.parseDouble(lines.get(4)) * 1000);
                    boolean playing = state.equals("playing");
                    session.setMetadata(new MediaMetadata.Builder()
                        .putString(MediaMetadata.METADATA_KEY_TITLE, title)
                        .putString(MediaMetadata.METADATA_KEY_ARTIST, artist)
                        .putString(MediaMetadata.METADATA_KEY_DISPLAY_TITLE, title)
                        .putString(MediaMetadata.METADATA_KEY_DISPLAY_SUBTITLE, artist)
                        .putLong(MediaMetadata.METADATA_KEY_DURATION, durMs)
                        .build());
                    int pbState = playing ? PlaybackState.STATE_PLAYING
                        : state.equals("buffering") ? PlaybackState.STATE_BUFFERING : PlaybackState.STATE_PAUSED;
                    session.setPlaybackState(new PlaybackState.Builder()
                        .setActions(PlaybackState.ACTION_PLAY | PlaybackState.ACTION_PAUSE
                            | PlaybackState.ACTION_PLAY_PAUSE | PlaybackState.ACTION_SKIP_TO_NEXT
                            | PlaybackState.ACTION_SKIP_TO_PREVIOUS | PlaybackState.ACTION_STOP)
                        .setState(pbState, posMs, playing ? 1.0f : 0.0f)
                        .build());
                    NotificationManager nm = (NotificationManager) getSystemService(NOTIFICATION_SERVICE);
                    nm.notify(NOTIF_ID, buildNotification(title, artist, playing));
                    if (playing) { if (!wakeLock.isHeld()) wakeLock.acquire(10 * 60 * 1000L); }
                    else if (wakeLock.isHeld()) wakeLock.release();
                }
            } catch (Throwable ignored) {}
            try { Thread.sleep(600); } catch (InterruptedException e) { return; }
        }
    }

    @Override public int onStartCommand(Intent intent, int flags, int startId) {
        if (intent != null && intent.getAction() != null) {
            String a = intent.getAction();
            if (a.equals(A_TOGGLE)) writeCmd("toggle");
            else if (a.equals(A_NEXT)) writeCmd("next");
            else if (a.equals(A_PREV)) writeCmd("prev");
        }
        return START_STICKY;
    }

    @Override public IBinder onBind(Intent intent) { return null; }

    @Override public void onDestroy() {
        running = false;
        try { if (wakeLock != null && wakeLock.isHeld()) wakeLock.release(); } catch (Throwable ignored) {}
        try { if (session != null) session.release(); } catch (Throwable ignored) {}
        super.onDestroy();
    }
}
JAVA
    "$JAVA_HOME/bin/javac" -cp "$PLAT_JAR" -d dist/stub/classes dist/stub/src/com/kdmusic/ytmusic/Stub.java dist/stub/src/com/kdmusic/ytmusic/KdProvider.java dist/stub/src/com/kdmusic/ytmusic/PlaybackService.java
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
