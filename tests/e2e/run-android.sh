#!/usr/bin/env bash
# Capture diagnostics before the parent script shuts down the device.
set -euo pipefail
out=artifacts/android
mkdir -p "$out"
capture() {
  timeout 10 adb exec-out screencap -p > "$out/final.png" || true
  timeout 15 adb logcat -b all -d > "$out/logcat.txt" || true
  timeout 10 adb logcat -b crash -d > "$out/crash.txt" || true
  timeout 10 adb shell dumpsys activity activities > "$out/activities.txt" || true
}
trap capture EXIT

timeout 10 adb logcat -b main -b system -b crash -b events -c
# Quick boot can fall back to a cold boot after an emulator upgrade.
if timeout 10 adb shell pm path dev.spwnd.burnout | grep -q '^package:'; then
  timeout 30 adb uninstall dev.spwnd.burnout
fi
timeout 60 adb install "$RUNNER_TEMP/device/burnout.apk"
timeout 300 node tests/e2e/android.mjs "$1"
