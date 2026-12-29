#!/usr/bin/env bash
# API 35 requires 7.2 GiB for userdata even with a smaller configured AVD.
# Keep room for APKs, screen captures, logcat and the PostgreSQL service.
set -euo pipefail

if [[ "${RUNNER_ENVIRONMENT:-}" == github-hosted && $# == 0 ]]; then
  df -h "$HOME"
  # Only on an ephemeral device runner. Native compilation and signing are
  # complete by this point. Keep the SDK for API 35 and the emulator tools.
  jobs=()
  for path in "${ANDROID_HOME:?}/ndk" /usr/share/dotnet /opt/ghc "${HOME:?}/.ghcup" \
              /opt/hostedtoolcache/CodeQL "$ANDROID_HOME"/platforms/android-* "$ANDROID_HOME"/build-tools/*; do
    [[ -d "$path" ]] || continue
    case "$path" in
      */platforms/android-35|*/build-tools/35.*) continue ;;
    esac
    sudo rm -rf -- "$path" &
    jobs+=("$!")
  done
  for pid in "${jobs[@]}"; do wait "$pid"; done
fi

df -h "$HOME"
free_kib=$(df -k --output=avail "$HOME" | tail -1)
if (( free_kib < 9 * 1024 * 1024 )); then
  echo "::error::Android emulator requires at least 9 GiB free on the AVD filesystem. Only $((free_kib / 1024)) MiB available."
  exit 1
fi
