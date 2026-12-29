#!/usr/bin/env bash
# Makes the keys for store builds and saves them as GitHub secrets. Works on Linux and macOS.
# Everything lives in ~/burnout-signing (or $BURNOUT_SIGNING_DIR). Keep that folder private
# and backed up: without the Android key and the update key you cannot ship to people who
# already have the app without help from Google or a new store build.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
dir=${BURNOUT_SIGNING_DIR:-$HOME/burnout-signing}
stop() { echo "$1" >&2; exit 1; }
fresh() { [[ ! -e "$dir/$1" ]] || stop "$dir/$1 already exists. Use it, or move it away first."; }
password() { openssl rand -hex 24 | tr -d '\n' > "$dir/$1"; }

usage() {
  cat <<'TEXT'
scripts/signing.sh android                  make the Google Play upload key
scripts/signing.sh apple                    make the certificate request to upload to Apple
scripts/signing.sh apple distribution.cer   turn the certificate from Apple into the signing file
scripts/signing.sh updates                  make the key and upload token for over-the-air updates
scripts/signing.sh upload                   save everything in the folder as GitHub secrets
TEXT
  exit 1
}

android() {
  command -v keytool >/dev/null || stop "Install Java first, for example: sudo apt install default-jdk-headless"
  fresh android.jks
  password android-password.txt
  keytool -genkeypair -storetype JKS -keystore "$dir/android.jks" -alias burnout-upload \
    -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Burnout" \
    -storepass:file "$dir/android-password.txt" -keypass:file "$dir/android-password.txt" 2>/dev/null
  echo "Made $dir/android.jks."
}

apple_request() {
  fresh apple.key
  openssl req -new -newkey rsa:2048 -nodes -keyout "$dir/apple.key" -out "$dir/apple.certSigningRequest" \
    -subj "/CN=Burnout Distribution" 2>/dev/null
  echo "Made $dir/apple.certSigningRequest. Upload it to Apple for an Apple Distribution certificate."
}

apple_finish() {
  local pem
  [[ -f "$1" ]] || stop "Cannot find $1."
  [[ -f "$dir/apple.key" ]] || stop "$dir/apple.key is missing. The certificate only works with the key that made its request."
  fresh apple.p12
  pem=$(openssl x509 -inform DER -in "$1" 2>/dev/null || openssl x509 -in "$1")
  [[ "$(openssl x509 -noout -pubkey <<< "$pem")" == "$(openssl pkey -in "$dir/apple.key" -pubout)" ]] ||
    stop "This certificate was made from a different request."
  printf '%s\n' "$pem" > "$dir/apple.pem"
  password apple-password.txt
  # The older algorithms are the ones every macOS version can import.
  openssl pkcs12 -export -inkey "$dir/apple.key" -in "$dir/apple.pem" -name "Apple Distribution" \
    -out "$dir/apple.p12" -passout "file:$dir/apple-password.txt" \
    -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1
  echo "Made $dir/apple.p12."
}

updates() {
  fresh ota.key
  cargo run --quiet --locked -p burnout-ota-tool -- keygen "$dir/ota.key" | sed 's/.*=//' > "$dir/ota-public.txt"
  password ota-upload-token.txt
  echo "Made $dir/ota.key. Put this line in the server's .env file:"
  echo "OTA_UPLOAD_TOKEN=$(cat "$dir/ota-upload-token.txt")"
}

put() { gh secret set "$1" >/dev/null; echo "  saved $1"; }
encoded() { base64 < "$dir/$2" | tr -d '\n' | put "$1"; }
profile() { # NAME FILE APP_ID
  openssl smime -inform DER -verify -noverify -in "$dir/$2" 2>/dev/null | grep -Fq "<string>$team.$3</string>" ||
    stop "$dir/$2 is not a profile for $3 in team $team."
  encoded "$1" "$2"
}

upload() {
  local team issuer key count
  gh auth status >/dev/null 2>&1 || stop "Sign in to GitHub first: gh auth login"
  if [[ -f "$dir/android.jks" ]]; then
    echo "Google Play signing"
    encoded ANDROID_KEYSTORE_BASE64 android.jks
    put ANDROID_KEYSTORE_PASSWORD < "$dir/android-password.txt"
    put ANDROID_KEY_PASSWORD < "$dir/android-password.txt"
    printf burnout-upload | put ANDROID_KEY_ALIAS
  fi
  if [[ -f "$dir/play.json" ]]; then
    echo "Google Play upload"
    grep -q '"private_key"' "$dir/play.json" || stop "$dir/play.json is not a service account key."
    put PLAY_SERVICE_ACCOUNT_JSON < "$dir/play.json"
  fi
  if [[ -f "$dir/apple.p12" ]]; then
    echo "Apple signing"
    team=$(openssl x509 -in "$dir/apple.pem" -noout -subject -nameopt sep_multiline | sed -nE 's/^ *OU ?= ?//p')
    [[ "$team" =~ ^[A-Z0-9]{10}$ ]] || stop "Cannot read the Apple team from the certificate."
    [[ -f "$dir/app.mobileprovision" && -f "$dir/widget.mobileprovision" ]] ||
      stop "Save the two profiles as $dir/app.mobileprovision and $dir/widget.mobileprovision."
    profile IOS_APP_PROFILE_BASE64 app.mobileprovision dev.spwnd.burnout
    profile IOS_WIDGET_PROFILE_BASE64 widget.mobileprovision dev.spwnd.burnout.widget
    printf %s "$team" | put APPLE_TEAM_ID
    encoded IOS_DISTRIBUTION_P12_BASE64 apple.p12
    put IOS_DISTRIBUTION_P12_PASSWORD < "$dir/apple-password.txt"
  fi
  count=$(find "$dir" -maxdepth 1 -name 'AuthKey_*.p8' | wc -l)
  if (( count > 0 )); then
    echo "TestFlight upload"
    (( count == 1 )) || stop "Keep only one AuthKey_*.p8 file in $dir."
    key=$(basename "$dir"/AuthKey_*.p8)
    if [[ ! -f "$dir/issuer-id.txt" ]]; then
      read -rp "  Issuer ID (shown above the keys in App Store Connect): " issuer
      [[ "$issuer" =~ ^[0-9a-fA-F-]{36}$ ]] || stop "That is not an Issuer ID."
      printf %s "$issuer" > "$dir/issuer-id.txt"
    fi
    put ASC_ISSUER_ID < "$dir/issuer-id.txt"
    key=${key#AuthKey_}
    printf %s "${key%.p8}" | put ASC_KEY_ID
    encoded ASC_PRIVATE_KEY_BASE64 "AuthKey_$key"
  fi
  if [[ -f "$dir/ota.key" ]]; then
    echo "Over-the-air updates"
    tr -d '\n' < "$dir/ota.key" | put BURNOUT_OTA_PRIVATE_KEY
    put BURNOUT_OTA_UPLOAD_TOKEN < "$dir/ota-upload-token.txt"
    gh variable set BURNOUT_OTA_PUBKEY --body "$(cat "$dir/ota-public.txt")"
  fi
}

mkdir -p "$dir"
case "${1:-}" in
  android) android ;;
  apple) if [[ -n "${2:-}" ]]; then apple_finish "$2"; else apple_request; fi ;;
  updates) updates ;;
  upload) upload ;;
  *) usage ;;
esac
