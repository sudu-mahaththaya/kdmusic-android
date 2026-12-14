#!/bin/sh
# KD Music Android on-device smoke test (encodes the manual PROGRESS.md
# tap checklist so regressions are one command):
#
#   install -> launch -> no FATAL EXCEPTION -> Home renders ->
#   (optional) tap first track -> screenshot evidence in dist/smoke-*.png
#
# Usage:
#   ./adb-smoke.sh [--tap-play] [apk]
#     apk        APK to install (default: dist/kdmusic-android.apk)
#     --tap-play also tap the first "Play …" row on Home and screenshot
#                the playing screen (needs python3 for UI-dump parsing)
#   SKIP_INSTALL=1 ./adb-smoke.sh   # test what's already installed
#   ADB=/path/to/adb                  # override the adb binary
#
# The phone must be connected and unlocked (lockscreen blocks taps and
# screencaps). Exit code 0 + "SMOKE_OK" at the end means pass.
set -eu
cd "$(dirname "$0")"

APK="dist/kdmusic-android.apk"
TAP_PLAY=0
for arg in "$@"; do
    case "$arg" in
        --tap-play) TAP_PLAY=1 ;;
        -*) echo "unknown option: $arg" >&2; exit 2 ;;
        *) APK="$arg" ;;
    esac
done

ADB="${ADB:-}"
if [ -z "$ADB" ]; then
    if [ -x "$HOME/android-sdk/platform-tools/adb" ]; then
        ADB="$HOME/android-sdk/platform-tools/adb"
    else
        ADB="$(command -v adb || true)"
    fi
fi
[ -n "$ADB" ] && [ -x "$ADB" ] || { echo "error: adb not found (set ADB=)"; exit 1; }

PKG="com.kdmusic.ytmusic"
ACT="$PKG/.MainActivity"
mkdir -p dist

dev() { "$ADB" "$@"; }
fail() { echo "SMOKE_FAIL: $*" >&2; exit 1; }

echo "== waiting for device"
dev wait-for-device
BOOT=$(dev shell getprop sys.boot_completed 2>/dev/null | tr -d '\r\n' || true)
if [ "$BOOT" != "1" ]; then
    echo "   device still booting (sys.boot_completed='$BOOT'); waiting up to 60s…"
    i=0
    while [ $i -lt 60 ]; do
        BOOT=$(dev shell getprop sys.boot_completed 2>/dev/null | tr -d '\r\n' || true)
        [ "$BOOT" = "1" ] && break
        sleep 1; i=$((i + 1))
    done
    [ "$BOOT" = "1" ] || fail "device never finished booting"
fi
dev devices | grep -q 'device$' || fail "no authorized device (unlock the phone?)"

if [ "${SKIP_INSTALL:-0}" != "1" ]; then
    [ -f "$APK" ] || fail "APK not found: $APK (run ./build-apk.sh first)"
    echo "== install -r $APK"
    dev install -r "$APK" | tail -2
fi

# Grant notifications up front so the first-run permission dialog never
# intercepts taps/screencaps during the scripted checks.
dev shell pm grant "$PKG" android.permission.POST_NOTIFICATIONS >/dev/null 2>&1 || true

echo "== launch $ACT"
dev shell am force-stop "$PKG" >/dev/null 2>&1 || true
dev shell logcat -c >/dev/null 2>&1 || true
dev shell am start -W -n "$ACT" | grep -E "Status:|Activity:" || true
sleep 3
PID=$(dev shell pidof "$PKG" 2>/dev/null | tr -d '\r\n' || true)
[ -n "$PID" ] || fail "$PKG is not running after launch"
echo "   running (pid $PID)"

check_no_fatal() {
    if dev logcat -d -t 400 2>/dev/null | grep -q "FATAL EXCEPTION"; then
        echo "--- logcat tail ---" >&2
        dev logcat -d -t 400 2>/dev/null | grep -A 15 "FATAL EXCEPTION" >&2 || true
        fail "FATAL EXCEPTION in logcat"
    fi
}
check_no_fatal

dump_ui() {
    dev shell uiautomator dump /sdcard/kd-smoke-ui.xml >/dev/null 2>&1 || true
    dev pull /sdcard/kd-smoke-ui.xml "$1" >/dev/null 2>&1 || true
}

echo "== Home must render (retry while the feed loads)"
OK=0
i=0
while [ $i -lt 10 ]; do
    dump_ui dist/smoke-ui-home.xml
    if grep -q "KD MUSIC" dist/smoke-ui-home.xml 2>/dev/null; then OK=1; break; fi
    sleep 2; i=$((i + 1))
done
[ "$OK" = "1" ] || fail "Home feed never rendered 'KD MUSIC' header (network? signed-out home empty?)"
echo "   Home rendered"

shot() {
    dev shell screencap -p /sdcard/kd-smoke.png >/dev/null 2>&1 || fail "screencap failed (phone locked?)"
    dev pull /sdcard/kd-smoke.png "$1" >/dev/null 2>&1 || fail "pulling screenshot failed"
    echo "   screenshot: $1 ($(wc -c < "$1") bytes)"
}
shot dist/smoke-home.png

if [ "$TAP_PLAY" = "1" ]; then
    echo "== tap first track on Home (scroll first: LazyColumn virtualizes rows)"
    command -v python3 >/dev/null || fail "--tap-play needs python3 to parse the UI dump"
    SIZE=$(dev shell wm size 2>/dev/null | tr -d '\r' | sed -n 's/.* \([0-9]*x[0-9]*\)/\1/p' | tail -1)
    W=${SIZE%x*}; H=${SIZE#*x}
    FOUND=0
    i=0
    while [ $i -lt 10 ]; do
        dump_ui dist/smoke-ui-home.xml
        if grep -q "Quick picks" dist/smoke-ui-home.xml 2>/dev/null; then FOUND=1; break; fi
        if [ -n "$W" ] && [ -n "$H" ]; then
            # Slow drags (650ms) scroll Compose lists far more reliably
            # over adb than fast flings, which sometimes get eaten.
            CX=$((W / 2)); Y1=$((H * 3 / 4)); Y2=$((H / 3))
            dev shell input swipe $CX $Y1 $CX $Y2 650; sleep 1
        else
            break
        fi
        i=$((i + 1))
    done
    [ "$FOUND" = "1" ] || fail "never reached 'Quick picks' on Home"
    CENTER=$(python3 - dist/smoke-ui-home.xml <<'PY'
import re, sys
import xml.etree.ElementTree as ET
def center(bounds):
    n = list(map(int, re.findall(r"\d+", bounds)))
    return (n[0] + n[2]) // 2, (n[1] + n[3]) // 2
tree = ET.parse(sys.argv[1])
nodes = list(tree.iter("node"))
for el in nodes:
    desc = el.get("content-desc") or ""
    if desc.startswith("Play "):
        print("%d %d" % center(el.get("bounds")))
        break
else:
    # Compose does not expose the row content-desc to uiautomator; tap the
    # first track title under the "Quick picks" heading instead.
    seen = False
    for el in nodes:
        t = el.get("text") or ""
        if t == "Quick picks":
            seen = True
            continue
        if seen and t:
            print("%d %d" % center(el.get("bounds")))
            break
PY
) || fail "UI dump parse failed"
    [ -n "$CENTER" ] || fail "no track row found under 'Quick picks' to tap"
    echo "   tapping Play row at $CENTER"
    # shellcheck disable=SC2086
    dev shell input tap $CENTER
    sleep 5
    check_no_fatal
    shot dist/smoke-playing.png
fi

echo "SMOKE_OK"
