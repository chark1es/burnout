#!/usr/bin/env bash
set -euo pipefail
trap 'echo "::error::Failed (exit $?): $BASH_COMMAND"; exit 1' ERR

export ANDROID_AVD_HOME="$HOME/.android/avd"
export ANDROID_SERIAL=emulator-5554
out=artifacts/android
log="$out/emulator-$1.log"
booted=false
mkdir -p "$ANDROID_AVD_HOME" "$out"
timeout 20 avdmanager create avd --name burnout --device pixel_5 \
  --package 'system-images;android-35;google_apis;x86_64' <<< no
config="$ANDROID_AVD_HOME/burnout.avd/config.ini"
sed -i '/^disk\.dataPartition\.size[[:space:]]*=/d' "$config"
echo 'disk.dataPartition.size=3072M' >> "$config"

# Check again after installing the system image, before creating userdata.
bash tests/e2e/device-space.sh --check-only
"$ANDROID_HOME/emulator/emulator" -avd burnout -port 5554 -cores 2 -accel on \
  -no-window -gpu swiftshader_indirect -noaudio -no-boot-anim -no-snapshot -no-metrics > "$log" 2>&1 &
emulator=$!

finish() {
  local status=$1
  # Cover the whole post-boot period, including service probes and installation.
  # Bound these independently so a stuck display cannot prevent log capture.
  if [[ "$booted" == true ]]; then
    timeout 15 adb exec-out screencap -p > "$out/final.png" &
    local screen=$!
    timeout 15 adb logcat -b all -d | sed -E 's/[a-zA-Z0-9_-]{43}/[redacted]/g' > "$out/logcat.txt" &
    local logs=$!
    timeout 10 adb logcat -b crash -d > "$out/crash.txt" &
    local crash=$!
    timeout 10 adb shell dumpsys activity activities > "$out/activities.txt" &
    local activities=$!
    wait "$screen" "$logs" "$crash" "$activities" || true
  fi
  if (( status != 0 )); then tail -80 "$log"; fi
  if kill -0 "$emulator" 2>/dev/null; then
    timeout 5 adb emu kill || true
    timeout 10 tail --pid="$emulator" -f /dev/null || kill -KILL "$emulator" || true
    wait "$emulator" || true
  fi
  if (( status != 0 )); then exit 1; fi
}
trap 'finish "$?"' EXIT

# Android can report sys.boot_completed before system services are usable.
# All preparation commands share one deadline. Retry only idempotent operations.
wait_for_shell() {
  local expected=$1
  shift
  local remaining limit reply='' status=0
  while (( SECONDS < deadline )); do
    if ! kill -0 "$emulator" 2>/dev/null; then
      echo "::error::Emulator exited while waiting for adb shell $*"
      exit 1
    fi
    remaining=$((deadline - SECONDS))
    limit=$((remaining < 12 ? remaining : 12))
    (( limit > 0 )) || break
    status=0
    reply=$(timeout -k 1 "$limit" adb shell "$@" 2>&1) || status=$?
    if (( status == 0 )) && [[ "$reply" =~ $expected ]]; then return 0; fi
    if [[ "$booted" == true ]]; then
      echo "Waiting for adb shell $* (exit $status): ${reply:0:300}"
    fi
    sleep 1
  done
  echo "::error::Deadline exceeded for adb shell $* (exit $status): ${reply:0:300}"
  exit 1
}

deadline=$((SECONDS + 140))
wait_for_shell '^1$' getprop sys.boot_completed
booted=true
echo "Android booted after ${SECONDS}s, waiting for services"
deadline=$((SECONDS + 90))
wait_for_shell '^package:' pm path android
wait_for_shell 'INPUT MANAGER|Input (Reader|Dispatcher|Manager) State' dumpsys input
wait_for_shell '^(null|[0-9.]+)$' settings get global window_animation_scale
wait_for_shell 'Physical size:' wm size
wait_for_shell '' input keyevent 82
wait_for_shell '' input keyevent HOME
for setting in window_animation_scale transition_animation_scale animator_duration_scale; do
  wait_for_shell '' settings put global "$setting" 0
done

# Avoid store updates, account sync and indexing on this disposable AVD.
# Keep Play services, launcher, WebView, IME, permissions and health intact.
timeout -k 2 15 adb shell '
  pm list packages -e --user 0 | while read -r entry; do
    name=${entry#package:}
    case "$name" in
      com.android.vending|com.google.android.syncadapters.contacts|com.google.android.syncadapters.calendar|\
      com.google.android.googlequicksearchbox|com.google.android.apps.photos|com.google.android.gm|\
      com.google.android.apps.maps|com.google.android.apps.wellbeing)
        pm disable-user --user 0 "$name" </dev/null || echo "Could not disable $name"
        ;;
    esac
  done
' || echo "::warning::Could not finish disabling optional Google apps"

bash tests/e2e/run-android.sh "$1" &
checks=$!
status=0
wait -n -p finished "$checks" "$emulator" || status=$?
if [[ "$finished" == "$emulator" ]]; then
  kill "$checks" 2>/dev/null || true
  echo '::error::Emulator exited during device checks'
  exit 1
fi
exit "$status"
