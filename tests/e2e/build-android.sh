#!/usr/bin/env bash
# Run from the repository root after the Android toolchain action.
set -euo pipefail
umask 077

build=(cargo tauri android build --ci --apk --target x86_64 --config '{"build":{"beforeBuildCommand":null}}')
outputs=src-tauri/gen/android/app/build/outputs
dist="$RUNNER_TEMP/device"
mkdir "$dist"
case "$1" in
  debug)
    export BURNOUT_API_URL=http://10.0.2.2:8082
    cargo build --locked -p burnout-ota-tool --bin burnout-ota-tool
    tool=target/debug/burnout-ota-tool
    key="$RUNNER_TEMP/ota.key"
    public=$("$tool" keygen "$key")
    export BURNOUT_OTA_PUBKEY="${public#BURNOUT_OTA_PUBKEY=}"
    export BURNOUT_OTA_URL=https://updates.invalid/manifest.json
    "$tool" pack "$key" crates/ui/dist "$dist/1.0.1" 1.0.1 2 2 \
      https://updates.invalid/1.0.1.zip "Working interface"
    # A valid, renderable bundle that never calls ota_ready.
    mkdir "$RUNNER_TEMP/unconfirmed"
    echo '<!doctype html><title>Pending</title><h1>Unconfirmed 1.0.2</h1>' > "$RUNNER_TEMP/unconfirmed/index.html"
    "$tool" pack "$key" "$RUNNER_TEMP/unconfirmed" "$dist/1.0.2" 1.0.2 2 2 \
      https://updates.invalid/1.0.2.zip "Unconfirmed interface"
    rm "$key"
    # Tauri initializes the plugins once. Gradle packages separate APKs
    # while both native targets share the host build and toolchain.
    "${build[@]}" --debug --target aarch64 --split-per-abi
    cp "$outputs"/apk/x86_64/debug/*.apk "$dist/burnout.apk"
    # Library instrumentation is self-contained. Ship it with the debug device inputs.
    (cd src-tauri/gen/android && ./gradlew :tauri-plugin-burnout:assembleDebugAndroidTest)
    cp crates/plugin/android/build/outputs/apk/androidTest/debug/*.apk "$dist/widgets.apk"
    apksigner verify "$dist/widgets.apk"
    ;;
  release)
    # Use the app's release signing configuration and R8.
    export ANDROID_KEYSTORE_PATH="$RUNNER_TEMP/smoke.jks" ANDROID_KEY_ALIAS=smoke
    password=$(openssl rand -hex 24)
    export ANDROID_KEYSTORE_PASSWORD="$password" ANDROID_KEY_PASSWORD="$password"
    keytool -genkeypair -noprompt -keystore "$ANDROID_KEYSTORE_PATH" -alias smoke \
      -storepass:env ANDROID_KEYSTORE_PASSWORD -keypass:env ANDROID_KEY_PASSWORD \
      -keyalg RSA -keysize 2048 -validity 2 -dname "CN=Burnout CI"
    "${build[@]}"
    test -s "$outputs/mapping/universalRelease/mapping.txt"
    cp "$outputs"/apk/universal/release/*.apk "$dist/burnout.apk"
    ;;
  *) exit 2 ;;
esac
apksigner verify "$dist/burnout.apk"
