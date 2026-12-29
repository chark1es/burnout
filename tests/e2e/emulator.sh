#!/usr/bin/env bash
set -euo pipefail

export ANDROID_AVD_HOME="$HOME/.android/avd"
export ANDROID_SERIAL=emulator-5554
avd="$ANDROID_AVD_HOME/burnout.avd"
mkdir -p "$ANDROID_AVD_HOME" artifacts/android
if [[ ! -d "$avd" ]]; then
  avdmanager create avd --name burnout --device pixel_5 \
    --package 'system-images;android-35;google_apis;x86_64' <<< no
  # Replace any image default instead of relying on duplicate key ordering.
  sed -i '/^disk\.dataPartition\.size[[:space:]]*=/d' "$avd/config.ini"
  echo 'disk.dataPartition.size=3072M' >> "$avd/config.ini"
fi

mode=-no-snapshot-save
if [[ "$1" == snapshot ]]; then mode=-no-snapshot-load; fi
log="artifacts/android/emulator-$1.log"
df -h "$ANDROID_AVD_HOME"
"$ANDROID_HOME/emulator/emulator" -avd burnout -port 5554 -cores 2 -accel on \
  -no-window -gpu swiftshader_indirect -noaudio -no-boot-anim "$mode" > "$log" 2>&1 &
emulator=$!

shutdown() {
  if kill -0 "$emulator" 2>/dev/null; then
    timeout 10 adb emu kill || true
    timeout 45 tail --pid="$emulator" -f /dev/null || kill -KILL "$emulator" || true
    wait "$emulator" || true
  fi
}
trap shutdown EXIT
failed_boot() {
  echo "::error::$1"
  tail -80 "$log"
  exit 1
}

deadline=$((SECONDS + 180))
while true; do
  kill -0 "$emulator" 2>/dev/null || failed_boot 'Emulator exited during boot'
  if [[ $(timeout 3 adb shell getprop sys.boot_completed 2>/dev/null) == 1 ]]; then break; fi
  (( SECONDS < deadline )) || failed_boot 'Emulator boot timed out'
  sleep 1
done

if [[ "$1" == snapshot ]]; then
  shutdown
  trap - EXIT
  if [[ ! -s "$avd/snapshots/default_boot/snapshot.pb" ]]; then
    echo '::warning::Quick boot unavailable. Caching the initialized AVD for cold boot.'
  fi
  exit 0
fi

timeout 10 adb shell input keyevent 82
timeout 10 adb shell input keyevent HOME
for setting in window_animation_scale transition_animation_scale animator_duration_scale; do
  timeout 10 adb shell settings put global "$setting" 0
done
bash tests/e2e/run-android.sh "$1" &
checks=$!
status=0
wait -n -p finished "$checks" "$emulator" || status=$?
if [[ "$finished" == "$emulator" ]]; then
  kill "$checks" 2>/dev/null || true
  failed_boot 'Emulator exited during device checks'
fi
exit "$status"
