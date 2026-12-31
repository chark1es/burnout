#!/usr/bin/env bash
set -euo pipefail
binary=${1:?Expected the linked app executable}
map=${2:?Expected its linker map}

fail() {
  echo "::error::Burnout iOS plugin check failed for $binary. $*" >&2
  exit 1
}

[[ -x "$binary" ]] || fail "Missing app executable."
[[ -s "$map" ]] || fail "Missing linker map at $map."

# The release strip step can remove the C symbol name. In the link map only
# live symbols have addresses. Dead-stripped entries start with <<dead>>.
awk '$1 ~ /^0x/ && $NF == "_init_plugin_burnout" { live = 1 } END { exit !live }' "$map" ||
  fail "init_plugin_burnout was not linked into the app."

# Read runtime method metadata, which survives stripping. A selector string
# anywhere in the binary would not prove this class implements the command.
methods=$(xcrun dyld_info -objc "$binary") || fail "Cannot inspect Objective-C metadata."
selectors=(
  healthStatus: healthRequest: healthRead: healthOpenSettings: locationRead:
  widgetUpdate:error: timerSchedule:error: timerCancel:
  shareFile:error: pickFile: haptic:error:
)
missing=()
for selector in "${selectors[@]}"; do
  if [[ "$methods" != *"-[BurnoutPlugin $selector]"* ]]; then
    missing+=("$selector")
  fi
done
if (( ${#missing[@]} )); then
  fail "Missing Objective-C instance methods on BurnoutPlugin: ${missing[*]}"
fi
echo "Verified init_plugin_burnout and all ${#selectors[@]} BurnoutPlugin commands."
