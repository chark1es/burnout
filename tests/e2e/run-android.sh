#!/usr/bin/env bash
set -euo pipefail
trap 'echo "::error::Failed (exit $?): $BASH_COMMAND"; exit 1' ERR

timeout 10 adb logcat -b main -b system -b crash -b events -c
timeout 45 adb install "$RUNNER_TEMP/device/burnout.apk"
if [[ "$1" == release ]]; then
  timeout 180 node tests/e2e/android.mjs release
  exit 0
fi
[[ "$1" == debug ]]

# Isolate hangs as well as assertion failures. Save evidence before the next
# phase changes the screen and four more app launches rotate the log buffers.
failures=()
run_check() {
  local name=$1 limit=$2 start=$SECONDS status=0
  echo "Running $name (limit ${limit}s)"
  local -a command=(node tests/e2e/android.mjs "$name")
  if [[ "$name" == account ]]; then command=(bash tests/e2e/stack.sh android "${command[@]}"); fi
  timeout -k 2 "$limit" "${command[@]}" || status=$?
  echo "$name finished after $((SECONDS - start))s (exit $status)"
  if (( status == 0 )); then return; fi

  failures+=("$name (exit $status)")
  timeout 8 adb exec-out screencap -p > "artifacts/android/$name-failure.png" &
  local screen=$!
  timeout 8 adb logcat -b all -d | sed -E 's/[a-zA-Z0-9_-]{43}/[redacted]/g' > "artifacts/android/$name-logcat.txt" || true
  wait "$screen" || true
}

# Two-core runner: ~120s to reach navigation, ~25s per app relaunch.
# OTA has four launches and may also wait for a 45s update check.
run_check workout-navigation 220
run_check keyboard 75
run_check editor 100
run_check account 125
run_check upgrade 65
run_check ota 180
run_check widgets 60
run_check crashes 20
if (( ${#failures[@]} )); then
  printf '::error::Android check failed: %s\n' "${failures[@]}"
  exit 1
fi
