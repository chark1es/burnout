#!/usr/bin/env bash
set -euo pipefail
trap 'echo "::error::Failed (exit $?): $BASH_COMMAND"; exit 1' ERR

timeout 10 adb logcat -b main -b system -b crash -b events -c
timeout 45 adb install "$RUNNER_TEMP/device/burnout.apk"
timeout 330 node tests/e2e/android.mjs "$1"

# Launcher differences must not consume the mandatory checks' time budget.
if [[ "$1" == debug ]]; then
  timeout 40 node tests/e2e/android.mjs widget || echo '::warning::Optional history widget could not be placed'
fi
