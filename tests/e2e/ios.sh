#!/usr/bin/env bash
# The workflow bounds cold boot and setup. Start the app deadline only after launch.
set -euo pipefail
out=artifacts/ios
app=src-tauri/gen/apple/build/Build/Products/debug-iphonesimulator/Burnout.app
mkdir -p "$out"
phone=$(xcrun simctl list devices available -j | python3 -c '
import json, sys
devices = json.load(sys.stdin)["devices"]
phones = [(tuple(map(int, runtime.split(".iOS-")[1].split("-"))), "Pro Max" in d["name"], d["udid"])
          for runtime, group in devices.items() if ".iOS-" in runtime
          for d in group if d["name"].startswith("iPhone")]
if not phones: sys.exit("No available iPhone simulator")
print(max(phones)[2])')
finish() {
  if [[ "$1" != 0 ]]; then
    xcrun simctl io "$phone" screenshot "$out/failure.png" || true
    xcrun simctl spawn "$phone" log show --last 2m --predicate 'process == "Burnout"' >"$out/simulator.log" || true
  fi
  xcrun simctl shutdown "$phone" || true
}
trap 'finish "$?"' EXIT
xcrun simctl bootstatus "$phone" -b >"$out/boot.log" &
boot=$!
# Compile while booting. Vision is bundled with macOS and runs locally.
xcrun swiftc tests/e2e/welcome.swift -o "$RUNNER_TEMP/welcome"
wait "$boot"
xcrun simctl install "$phone" "$app"
launch=$(xcrun simctl launch --stdout="$PWD/$out/stdout.log" --stderr="$PWD/$out/stderr.log" "$phone" dev.spwnd.burnout)
echo "$launch"
pid=${launch##* }
[[ "$pid" =~ ^[0-9]+$ ]]
deadline=$((SECONDS + 55))
while (( SECONDS < deadline )); do
  sleep 3
  kill -0 "$pid" || { echo "::error::Burnout exited on launch"; exit 1; }
  xcrun simctl io "$phone" screenshot "$out/welcome.png"
  if "$RUNNER_TEMP/welcome" "$out/welcome.png" >"$out/text.txt"; then
    sleep 2
    kill -0 "$pid"
    exit 0
  fi
done
cat "$out/text.txt"
echo "::error::Did not see the Burnout welcome screen"
exit 1
