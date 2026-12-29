# Releasing Burnout

The Android package and Apple app ID are `dev.spwnd.burnout`. The iOS extension is `dev.spwnd.burnout.widget`. Both Apple targets share `group.dev.spwnd.burnout`. The app supports Android 8 (API 26) and iOS 15. The Lock Screen widget requires iOS 16.

## Deploy the account service first

Skip deployment for an edition without accounts. For a connected build, keep the API compatible with already installed clients. The [backend guide](BACKEND.md) has the deployment commands and recovery procedure. The local Compose stack has public credentials and a fake model.

1. Choose the hosting region and backup lifetime. Provision a dedicated PostgreSQL 17 database with encrypted storage and backups. Use verified TLS (`sslmode=verify-full`). Create an owner for migrations and an unprivileged `burnout_app` login for the service. Rehearse a restore that invalidates sessions and reapplies deletions.
2. Build [the server image](../server/Dockerfile). Pin an immutable version in the [production overlay](../deploy/overlays/production). Configure the ingress hostname, TLS certificate (`burnout-tls`), private network rules and exact `TRUSTED_PROXIES` count. Expose the API over HTTPS only. Keep metrics private. Disable logging of bodies, headers, query strings and SQL parameters at every layer.
3. Provision [the two Secrets](../deploy/overlays/production/secrets.example.yaml) from a secret manager. Put the owner’s `DATABASE_URL` in `burnout-migrator` and the runtime login’s `DATABASE_URL` in `burnout-runtime`. Keep all provider credentials on the server. The app needs only the public origin.
4. For estimates, create a funded OpenRouter account and a limited key. Set **ZDR only** for both model groups, exclude Safety Retention and disable prompt and response logging, training and data sharing. [OpenRouter’s per-request flag follows the account settings](https://openrouter.ai/docs/guides/features/zdr). Set `OPENROUTER_API_KEY` in the runtime Secret. Check `OPENROUTER_MODEL` supports images and strict structured output on an eligible route. Set a budget and `ESTIMATES_DAILY_LIMIT`. Leave the key unset to disable inference. Keep the privacy restrictions if no route is available.
5. For resets, verify a sender with the mail provider. Add `SMTP_FROM` and an implicit TLS `SMTP_URL` such as `smtps://user:password@mail.example.org:465` to the runtime Secret. Omit both to disable resets. Check delivery and code expiry with a disposable account.
6. Review the rendered overlay and apply it as described in [Production](BACKEND.md#production). The init container runs migrations before serving. Check `/readyz` and `/v1/config`, then sign in, sync two devices and delete a disposable account. Check a real estimate with synthetic input and confirm the provider settings and log contents.

## Choose the service for both store builds

Set the repository Actions **variable** `BURNOUT_API_URL` before tagging. Use a canonical lowercase HTTPS origin such as `https://api.example.org`. An optional nondefault port is allowed. Omit credentials, paths (including `/v1`), query strings and fragments. A trailing slash is removed. A missing or invalid value stops the workflow before packaging.

Set it to exactly `none` to deliberately ship without accounts, sync or estimates. The workflow then passes an empty origin. Signed UI updates have separate configuration. Leave the two OTA variables unset for a completely offline edition.

The Rust host embeds the origin during Android packaging and during the iOS static library build. Changing the repository variable does not redirect installed clients. A new origin needs a store build. Pull requests have no dependency on this variable. The Android debug job uses the emulator’s test server.

## Build and distribution model

[CI](../.github/workflows/ci.yml) runs on pull requests and pushes to main except documentation-only changes. Formatting and linting, domain tests and the Wasm build run in parallel. Android and iOS download the same Trunk output. The ordinary build uses Cargo’s `ci` profile for the UI, tests and simulator library. One Android debug build produces separate arm64 and x86_64 APKs. Fresh emulator runners use the x86_64 debug and R8 release APKs. You can rerun those checks for two days before the APKs and signed test bundles expire. iOS builds one unsigned arm64 simulator app and checks that the extension was embedded. Forks need no signing credentials.

[Store release](../.github/workflows/release.yml) runs on `v*` tags or manual dispatch. It reuses the checks with a release UI, then builds both platforms in parallel. The Android job signs an AAB and a universal APK. The Mac job builds an arm64 device archive, signs both targets and exports an IPA. Download the `signed-android` and `signed-ios` artifacts from the workflow run. A credentialed job can upload to its testing service independently of the other platform. No step promotes a build to production.

Use protected refs and GitHub environments named `release` and `ota`. Restrict deployment to trusted maintainers and reviewed commits. Add secrets under **Settings → Environments**. Use repository Actions variables for public configuration shared between environments. Base64 is just a transport encoding. Keep original keys and recovery material in a separate access-controlled backup. On macOS or Linux, `base64 < file | tr -d '\n'` emits a single line.

### Signing secrets in the release environment

| Name | How to obtain it |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Base64 of the upload keystore created below |
| `ANDROID_KEYSTORE_PASSWORD` | Password set when creating that keystore |
| `ANDROID_KEY_ALIAS` | Alias chosen for the upload key, e.g. `burnout-upload` |
| `ANDROID_KEY_PASSWORD` | Private key password, which can match the keystore password |
| `APPLE_TEAM_ID` | Team ID from Apple Developer membership details |
| `IOS_DISTRIBUTION_P12_BASE64` | Base64 of the Apple Distribution identity exported with its private key |
| `IOS_DISTRIBUTION_P12_PASSWORD` | Nonempty password chosen when exporting the P12 |
| `IOS_APP_PROFILE_BASE64` | Base64 of the app’s App Store Connect distribution profile |
| `IOS_WIDGET_PROFILE_BASE64` | Base64 of the widget’s separate App Store Connect distribution profile |

### Optional testing uploads in the release environment

| Name | How to obtain it |
| --- | --- |
| `PLAY_SERVICE_ACCOUNT_JSON` | Entire raw JSON service account key from Google Cloud, after granting app-specific testing access in Play Console |
| `ASC_ISSUER_ID` | Issuer ID under App Store Connect → Users and Access → Integrations → App Store Connect API |
| `ASC_KEY_ID` | ID of a team API key with permission to upload builds |
| `ASC_PRIVATE_KEY_BASE64` | Base64 of that key’s one-time `AuthKey_…p8` download |

Omit the Play secret to skip Play upload. Omit all three ASC secrets to skip TestFlight. Supply all three together to enable it. A missing signing secret fails its platform job.

### Optional UI updates

Leave repository variables `BURNOUT_OTA_URL` and `BURNOUT_OTA_PUBKEY` unset to disable updates. If enabled, set them to the HTTPS manifest address and hex public key respectively. The separate `ota` environment needs `BURNOUT_OTA_PRIVATE_KEY` (hex seed generated by the Rust tool) and `BURNOUT_OTA_UPLOAD_TOKEN` (scoped HTTPS PUT credential from the hosting provider). [OTA policy and setup](OTA.md) covers key generation, allowed changes and recovery.

## Android and Google Play

1. Register and verify a Google Play developer account, accept current agreements and create the Burnout listing. Set up a monitored developer contact and public support page. Reserve the package with the first signed bundle. Enroll in Play App Signing and keep its app signing key distinct from your upload key.
2. Generate an upload key outside the checkout. Record both passwords and the alias. Export the public certificate if the console asks for it.

   ```sh
   keytool -genkeypair -storetype JKS -keystore "$HOME/burnout-upload.jks" \
     -alias burnout-upload -keyalg RSA -keysize 3072 -validity 10000
   keytool -exportcert -rfc -keystore "$HOME/burnout-upload.jks" \
     -alias burnout-upload -file "$HOME/burnout-upload.pem"
   ```

3. Populate the four Android secrets. The workflow signs after Gradle finishes, then verifies both artifacts. The separately signed APK uses the upload key. If Google signs the Play install with a different key, these installs cannot update each other directly. Back up a log before changing installations.
4. Under **App content**, complete app access (provide the review login for restricted features), ads (none), age rating, target audience, privacy policy and [Health apps declaration](https://support.google.com/googleplay/android-developer/answer/14738291). Select **Activity and Fitness** and **Nutrition and Weight Management**. Describe workouts, the food diary, optional estimates and the Health Connect comparison. Complete the Health Connect permissions declaration with the merged release manifest, public policy and requested demonstration. Show how users opt in, see readings in day detail and revoke access. Do not request write, background or extended-history access.
5. Use an internal testing track, add testers and manually upload the first AAB to finish setup. For later automation, enable the Google Play Android Developer API in a Google Cloud project. Create a service account, invite its email under Play Console **Users and permissions**, grant only the app access needed to view it and release to testing tracks, then create a JSON key and set the optional secret. Check any account-specific closed testing and production access requirements in Play Console.
6. Check the release on a physical device, including the Health Connect rationale, partial permissions, local timer with the app backgrounded, file import and both widgets. Review the pre-launch report and Play-generated APKs before rollout.

| Read permission after `android.permission.health.` | User-facing reason |
| --- | --- |
| `READ_HEART_RATE` | Display heart rate range, average and samples during a workout |
| `READ_RESTING_HEART_RATE` | Show a resting value for comparison when present |
| `READ_ACTIVE_CALORIES_BURNED` | Show active energy over the logged interval |
| `READ_EXERCISE` | Show exercise time recorded by a connected source |

### Native libraries and 16 KB pages

The release uses NDK r29 and recent Android Gradle Plugin packaging. The signing script checks for all four ABIs, verifies 64-bit ELF LOAD alignment in the AAB and APK, and runs `zipalign -c -P 16 4` on the signed APK. Check [Android’s 16 KB guide](https://developer.android.com/guide/practices/page-sizes) when changing any native library. Run `bundletool dump config --bundle=Burnout.aab` and confirm `PAGE_ALIGNMENT_16K`. On a 16 KB test device, confirm `adb shell getconf PAGE_SIZE` returns `16384`, install a Play-generated build and exercise startup, storage and the WebView. An aligned standalone APK alone cannot verify Play delivery.

## Apple and TestFlight

1. Enroll in the Apple Developer Program, accept current agreements and create a Burnout app record in App Store Connect. In Certificates, Identifiers & Profiles, register the App Group and both explicit App IDs. Enable **App Groups** on both and associate the same group. Enable **HealthKit** on the app only. No clinical records, background delivery, remote push or HealthKit writes are needed.
2. From Keychain Access on a trusted Mac, request a certificate from a certificate authority and save the CSR. Use it to create an Apple Distribution certificate in the developer portal. Install the downloaded certificate on that Mac and export the identity, including its private key, from **My Certificates** as an encrypted P12.
3. Create two App Store Connect distribution provisioning profiles using this certificate, one per identifier. Regenerate them after changing capabilities or certificates. Set the five Apple signing secrets. CI installs the identity in a temporary keychain and checks each profile’s team, app identifier and entitlements before archiving. The keychain and installed profiles are removed on exit.
4. For development on a device, generate the Xcode project as in the README. Use development provisioning for both targets and select the same team. Verify Apple Health with partial or absent data, export on iPad, cancellation in Files, rest notifications, widget refresh at midnight and Lock Screen display. The simulator build cannot establish this behavior.
5. For [automated upload](https://developer.apple.com/help/app-store-connect/manage-builds/upload-builds/), generate an App Store Connect team API key with an upload-capable role such as Developer. Set the ASC secrets. After processing, resolve compliance questions, select internal TestFlight testers and check distribution status. External testing may require Beta App Review.

### Encryption and privacy manifests

The app uses SHA-256 for integrity and Ed25519 to verify signatures. Neither encrypts the workout log. The current host also links **rustls** for HTTPS, which supplies TLS outside Apple’s OS. The app therefore conservatively sets `ITSAppUsesNonExemptEncryption` to **YES** to retain export review. Do not assume the OS-only HTTPS exemption. Confirm classification and storefronts in App Store Connect, including any applicable French declaration. If Apple supplies a compliance code, set `ITSEncryptionExportComplianceCode` in the app plist. Set the Boolean to NO only after confirming that the complete shipped binary qualifies. See [Apple’s key definition](https://developer.apple.com/documentation/bundleresources/information-property-list/itsappusesnonexemptencryption) and [documentation table](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption/).

Inspect Xcode’s privacy report for the actual archive and SDKs. Both manifests declare App Group preferences. The app also declares local preferences, app-container and picker file metadata and elapsed-time measurement. Reconcile [required reasons](https://developer.apple.com/documentation/bundleresources/app-privacy-configuration/nsprivacyaccessedapitypes/nsprivacyaccessedapitypereasons) with each release.

## Privacy, deletion and review access

Publish [the privacy policy](PRIVACY.md) as public HTML without a login. Fill in the operator, contact, hosting region and maximum backup lifetime. Link it from both store listings and the app. Confirm that the in-app explanation covers sync of saved meal text. A successful estimate adds a diary entry automatically.

**Before enabling estimates**, show what will go to OpenRouter and its model provider. Get explicit permission before sending text or images. Include the text-only route and restored preferences. Allow refusal and manual entry. Camera permission alone cannot cover third-party AI processing. See [Apple guidelines 5.1.1 and 5.1.2](https://developer.apple.com/app-store/review/guidelines/#privacy) and [Google Play User Data](https://support.google.com/googleplay/android-developer/answer/10144311?hl=en).

### Store forms for the connected edition

Use [Apple’s App Privacy definitions](https://developer.apple.com/app-store/app-privacy-details/) and [Google’s Data safety definitions](https://support.google.com/googleplay/android-developer/answer/10787469?hl=en). Include optional accounts even though guest mode works. Reconcile all live versions, processors, logs and SDKs with these answers.

| Data and purpose | App Store Connect | Play Console |
| --- | --- | --- |
| Email, account ID, login and recovery | Email Address and User ID | Personal info → Email address and User IDs. Account management and security. Select email/username and password for account creation. |
| Workouts, food diary, nutrients and goals | Fitness and Health | Health and fitness → Fitness info and Health info. App functionality. |
| Notes, custom moves, figures, saved meal descriptions and preferences | Other User Content | App activity → Other user-generated content. App functionality. |
| Account-linked daily estimate use to enforce limits | Product Interaction | App activity → App interactions. App functionality and abuse prevention. |
| Optional photo sent for an estimate | Omit Photos or Videos only if every processor uses it solely to answer the live request and retains no copy | Declare Photos under Photos and videos. Mark ephemeral only if every hop processes in memory for this request alone. App functionality. |

- **Apple** — Mark retained account data linked to the user for App Functionality. No tracking. The app [privacy manifest](../src-tauri/gen/apple/burnout-app_iOS/PrivacyInfo.xcprivacy) reflects those categories. The widget declares no collection. The offline store job removes the account categories. Verify Xcode’s report against the final configuration.
- **Google** — Declare collection, optional when the user can stay a guest, and encryption in transit after verifying every endpoint. Include ephemeral transmissions. Saved food text and results persist through sync. Treat transfers to hosting, mail, OpenRouter and model providers as exempt from sharing only where contracts and practice meet the service provider definition or another stated exception. Otherwise disclose sharing. Never assume that zero retention establishes this exemption.
- **Both** — HealthKit and Health Connect readings are processed locally. The health and fitness declarations above cover user-entered and synced data. Audit infrastructure logs, IP-derived abuse counters, support channels, API diagnostics and any OTA host separately. Update the answers and manifests for any further retained data or independent processor use.

### Camera, photos and health

On iOS, verify the [camera and HealthKit prompts](../src-tauri/gen/apple/burnout-app_iOS/Info.plist). The camera is for a meal estimate. The file chooser grants the selected image. No full library or write access is needed. On Android the [manifest](../src-tauri/gen/android/app/src/main/AndroidManifest.xml) queries the system camera intent. Check the merged manifest has no direct camera, broad media or storage permission. The [Health Connect rationale](../crates/plugin/android/src/main/java/dev/spwnd/burnout/plugin/Health.kt) explains four optional reads. Check capture, selection, cancellation and refusal on both platforms. Verify manual entry works after refusal.

Review the iOS backup policy against [Apple guideline 5.1.3(ii)](https://developer.apple.com/app-store/review/guidelines/#health-and-health-research). Apple restricts storing personal health information in iCloud. The app saves no HealthKit readings. Its user-entered diaries are eligible for system backup. Check whether those files need exclusion before submission.

### Account deletion

Keep **You → your email → Delete account → Delete my account** available in the app. Verify password confirmation and removal from the live service and this device. Explain how to export first. Revoking sessions leaves local copies on other devices. See [Apple’s account deletion guidance](https://developer.apple.com/support/offering-account-deletion-in-your-app/).

The owner must also host a **public deletion page** and put its URL in Play Console’s Data safety form. Name Burnout and its developer. Provide a working request form or monitored email link that works without reinstalling the app. Explain identity verification, what is deleted, timing, backup retention and any exceptions. Never ask for a password by email. Assign an operator to verify requests, complete erasure and confirm the result. The service’s authenticated `DELETE /v1/me` endpoint alone does not provide this page. See [Google’s account deletion requirements](https://support.google.com/googleplay/android-developer/answer/13327111?hl=en).

### Review accounts and future payments

Register dedicated accounts with synthetic data for each store. Grant estimates from a protected operator shell with the owner database credential. For example, run `burnout-server grant reviewer@example.org estimates --days 30`. Keep access and quota available throughout review. Supply credentials privately in App Review notes and Play Console **App access**. Describe guest mode, the estimate and permission flows, deletion, and the absence of a purchase flow. Provide a separate disposable login for deletion. Revoke the grants and rotate credentials after review.

Estimates are gated by a server grant. There is no checkout. For a future digital sale, plan a store release with [Apple In-App Purchase](https://developer.apple.com/app-store/review/guidelines/#in-app-purchase) and [Google Play Billing](https://support.google.com/googleplay/android-developer/answer/9858738?hl=en). Review any applicable regional exceptions before relying on one. Implement purchase verification and restoration. Verify [App Store Server Notifications](https://developer.apple.com/documentation/appstoreservernotifications) and [Play real-time developer notifications](https://developer.android.com/google/play/billing/rtdn-reference). Fetch authoritative purchase status, map it to the account and reconcile renewals, expiry, refunds and revocation. Apply idempotent grants, extensions and revocations per source through [entitlements](../server/src/entitlements.rs). Update the forms and policy for purchase data.

## First release checklist

- [ ] Confirm the deployed API, TLS, reset delivery, provider privacy settings, quota, retention and restore procedure. Set `BURNOUT_API_URL` or explicitly choose `none`. Check the installed builds use the intended service.
- [ ] Match the workspace, Tauri and Xcode marketing versions with the `vX.Y.Z` tag. Ensure the workflow run number exceeds both prior store build numbers. Use a fresh dispatch for a new number.
- [ ] Confirm CI and server checks. Exercise signed builds on devices. Cover offline launch, v1 migration, two-device edits, manual food, estimates, permissions, sign-out, deletion and export. Include widgets at midnight, background rest and Android 16 KB delivery.
- [ ] Verify public privacy and deletion links, in-app disclosures, explicit AI consent, store forms, health declarations, review accounts and current SDK requirements. Check icons, screenshots, accessibility and support contacts.
- [ ] Protect environments, confirm encryption classification, record the OTA decision and back up signing material. Omit optional upload secrets for an artifacts-only run.
- [ ] Check upgrades in TestFlight and Play internal testing. Submit through each console. Stage rollout and retain a known-good revision compatible with the deployed database.
