#!/usr/bin/env bash
# Run on a disposable macOS runner after the static library has been built.
set -euo pipefail
umask 077
: "${APPLE_TEAM_ID:?}" "${IOS_DISTRIBUTION_P12_BASE64:?}" "${IOS_DISTRIBUTION_P12_PASSWORD:?}"
: "${IOS_APP_PROFILE_BASE64:?}" "${IOS_WIDGET_PROFILE_BASE64:?}" "${BURNOUT_STATICLIB:?}"
work=$(mktemp -d "$RUNNER_TEMP/burnout.XXXXXX")
chain="$work/signing.keychain-db"
profiles="$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"
previous=$(security default-keychain -d user | tr -d '" ')

cleanup() {
  security list-keychains -d user -s "$previous" || true
  security delete-keychain "$chain" || true
  for profile in "$work"/*.installed; do
    if [[ -f "$profile" ]]; then rm -f "$profiles/$(basename "$profile" .installed).mobileprovision"; fi
  done
  rm -rf "$work"
}
trap cleanup EXIT
password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$chain"
security set-keychain-settings -lut 3600 "$chain"
security unlock-keychain -p "$password" "$chain"
security list-keychains -d user -s "$chain" "$previous"
printf '%s' "$IOS_DISTRIBUTION_P12_BASE64" | base64 -D > "$work/dist.p12"
# Name the format. macOS cannot detect files made with OpenSSL 3 and blames the password.
security import "$work/dist.p12" -k "$chain" -f pkcs12 -t agg -P "$IOS_DISTRIBUTION_P12_PASSWORD" -T /usr/bin/codesign -T /usr/bin/security
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$chain" >/dev/null
if ! security find-identity -p codesigning "$chain" | grep -F 'Apple Distribution' | grep -Fq "$APPLE_TEAM_ID"; then
  echo '::error::The P12 has no valid Apple Distribution certificate with its private key for this team. Make it again with scripts/signing.sh.'
  exit 1
fi

mkdir -p "$profiles"
install_profile() {
  local id=$1 uuid
  base64 -D > "$work/$id.mobileprovision"
  security cms -D -i "$work/$id.mobileprovision" > "$work/$id.plist"
  uuid=$(plutil -extract UUID raw "$work/$id.plist")
  [[ "$uuid" =~ ^[0-9a-fA-F-]+$ && ! -e "$profiles/$uuid.mobileprovision" ]]
  touch "$work/$uuid.installed"
  cp "$work/$id.mobileprovision" "$profiles/$uuid.mobileprovision"
}
printf '%s' "$IOS_APP_PROFILE_BASE64" | install_profile dev.spwnd.burnout
printf '%s' "$IOS_WIDGET_PROFILE_BASE64" | install_profile dev.spwnd.burnout.widget
unset IOS_APP_PROFILE_BASE64 IOS_WIDGET_PROFILE_BASE64 IOS_DISTRIBUTION_P12_BASE64 IOS_DISTRIBUTION_P12_PASSWORD

python3 - "$work" <<'PY'
import os, pathlib, plistlib, sys
root = pathlib.Path(sys.argv[1])
team = os.environ["APPLE_TEAM_ID"]
profiles = {}
for app in ["dev.spwnd.burnout", "dev.spwnd.burnout.widget"]:
    profile = plistlib.loads((root / (app + ".plist")).read_bytes())
    grants = profile["Entitlements"]
    if (team not in profile["TeamIdentifier"] or
        grants["application-identifier"].split(".", 1)[1] != app or
        grants.get("get-task-allow") or "ProvisionedDevices" in profile or
        "group.dev.spwnd.burnout" not in grants["com.apple.security.application-groups"] or
        (app == "dev.spwnd.burnout" and not grants.get("com.apple.developer.healthkit"))):
        raise SystemExit(f"Check distribution profile and capabilities for {app}")
    profiles[app] = profile["UUID"]
options = dict(method="app-store-connect", destination="export", signingStyle="manual",
               signingCertificate="Apple Distribution", teamID=team, provisioningProfiles=profiles,
               manageAppVersionAndBuildNumber=False, uploadSymbols=True)
(root / "ExportOptions.plist").write_bytes(plistlib.dumps(options))
PY

version=$(plutil -extract version raw src-tauri/tauri.conf.json)
cd src-tauri/gen/apple
xcodebuild -quiet -project burnout-app.xcodeproj -scheme burnout-app_iOS -configuration release \
  -destination 'generic/platform=iOS' -archivePath "$work/Burnout.xcarchive" \
  BURNOUT_STATICLIB="$BURNOUT_STATICLIB" MARKETING_VERSION="$version" \
  CURRENT_PROJECT_VERSION="$GITHUB_RUN_NUMBER" DEVELOPMENT_TEAM="$APPLE_TEAM_ID" \
  CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY='Apple Distribution' \
  APP_PROFILE="$(plutil -extract UUID raw "$work/dev.spwnd.burnout.plist")" \
  WIDGET_PROFILE="$(plutil -extract UUID raw "$work/dev.spwnd.burnout.widget.plist")" archive
app="$work/Burnout.xcarchive/Products/Applications/Burnout.app"
# App Store Connect requires both descriptions even for read-only HealthKit access.
for key in NSHealthShareUsageDescription NSHealthUpdateUsageDescription; do
  if ! plutil -extract "$key" raw -expect string "$app/Info.plist" | grep -q '[^[:space:]]'; then
    echo "::error::Missing or empty $key in the archived app"
    exit 1
  fi
done
bash "$GITHUB_WORKSPACE/.github/scripts/check-ios-plugin.sh" "$app/Burnout" Externals/release-iphoneos.map
codesign --verify --strict "$app/PlugIns/BurnoutWidget.appex"
codesign --verify --strict "$app"
xcodebuild -quiet -exportArchive -archivePath "$work/Burnout.xcarchive" \
  -exportPath "$work/ipa" -exportOptionsPlist "$work/ExportOptions.plist"
mkdir -p "$GITHUB_WORKSPACE/artifacts"
cp "$work"/ipa/*.ipa "$GITHUB_WORKSPACE/artifacts/Burnout.ipa"
