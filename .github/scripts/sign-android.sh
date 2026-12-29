#!/usr/bin/env bash
set -euo pipefail
umask 077
: "${ANDROID_KEYSTORE_BASE64:?}" "${ANDROID_KEYSTORE_PASSWORD:?}" "${ANDROID_KEY_ALIAS:?}" "${ANDROID_KEY_PASSWORD:?}"
key=$(mktemp "$RUNNER_TEMP/upload.XXXXXX")
trap 'rm -f "$key"' EXIT
printf '%s' "$ANDROID_KEYSTORE_BASE64" | base64 --decode > "$key"
mkdir -p artifacts
output=src-tauri/gen/android/app/build/outputs
cp "$output"/bundle/universalRelease/*.aab artifacts/Burnout.aab
jarsigner -keystore "$key" -storepass:env ANDROID_KEYSTORE_PASSWORD \
  -keypass:env ANDROID_KEY_PASSWORD artifacts/Burnout.aab "$ANDROID_KEY_ALIAS"
jarsigner -verify artifacts/Burnout.aab | grep -F 'jar verified.'
zipalign -P 16 -f 4 "$output"/apk/universal/release/*-unsigned.apk "$RUNNER_TEMP/aligned.apk"
apksigner sign --ks "$key" --ks-key-alias "$ANDROID_KEY_ALIAS" \
  --ks-pass env:ANDROID_KEYSTORE_PASSWORD --key-pass env:ANDROID_KEY_PASSWORD \
  --out artifacts/Burnout.apk "$RUNNER_TEMP/aligned.apk"
apksigner verify artifacts/Burnout.apk
zipalign -c -P 16 4 artifacts/Burnout.apk

# Check ELF segments as well as APK alignment. Play generates fresh APKs from the AAB.
python3 - <<'PY'
from pathlib import Path
import os, subprocess, tempfile, zipfile
readelf = Path(os.environ['NDK_HOME']) / 'toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf'
for artifact in ['Burnout.apk', 'Burnout.aab']:
    with zipfile.ZipFile(Path('artifacts') / artifact) as archive:
        libs = [f for f in archive.namelist() if f.endswith('.so')]
        for abi in ['arm64-v8a', 'armeabi-v7a', 'x86', 'x86_64']:
            if not any(f'lib/{abi}/' in path for path in libs):
                raise SystemExit(f'{artifact} missing {abi}')
        for path in libs:
            if not any('/' + abi + '/' in path for abi in ['arm64-v8a', 'x86_64']):
                continue
            with tempfile.NamedTemporaryFile() as lib:
                lib.write(archive.read(path))
                lib.flush()
                output = subprocess.check_output([readelf, '-lW', lib.name], text=True)
                loads = [line.split() for line in output.splitlines() if line.strip().startswith('LOAD ')]
                if not loads or any(int(row[-1], 0) < 16384 for row in loads):
                    raise SystemExit(f'{path} lacks 16 KB alignment')
PY
