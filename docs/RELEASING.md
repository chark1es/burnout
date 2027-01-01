# Releasing Burnout

The Android package and Apple app ID are `dev.spwnd.burnout`. The iOS extension is `dev.spwnd.burnout.widget`. Both Apple targets share `group.dev.spwnd.burnout`. The app supports Android 8 (API 26) and iOS 15. The Lock Screen widget requires iOS 16.

## Set up automatic test builds

Do this once. Afterwards a `v1.1.0` tag sends the app to Google Play internal and closed testing and to TestFlight, and a `ui-v1.1.1` tag sends an over-the-air update. No Mac is needed. Everything secret stays in `~/burnout-signing` on your computer and in GitHub's secrets.

### 1. Before any store work

1. Put the server online with the [backend guide](BACKEND.md) and note its address, such as `https://api.example.org`.
2. Check the operator, contact address, hosting country and backup period in [PRIVACY.md](PRIVACY.md) and [TERMS.md](TERMS.md). The app and website show them. Commit any change to main before you tag.
3. Install the [GitHub CLI](https://cli.github.com), run `gh auth login`, then tell GitHub where the server is: `gh variable set BURNOUT_API_URL --body https://api.example.org`

### 2. Over-the-air updates

The address and public key are built into the app, so set them **before the first store build**. Skip this step to ship without updates. [OTA.md](OTA.md) explains what the stores allow.

1. Run `scripts/signing.sh updates`.
2. Put the `OTA_UPLOAD_TOKEN=...` line it prints into the server's `.env` file and run `docker compose up -d` there.
3. `gh variable set BURNOUT_OTA_URL --body https://api.example.org/updates/manifest.json`

### 3. Google Play

1. Create a [Play Console account](https://play.google.com/console/signup) ($25, once) and finish the identity checks.
2. **Create app**, name it, choose App and Free.
3. Run `scripts/signing.sh android`.
4. Let GitHub upload builds. In [Google Cloud](https://console.cloud.google.com/) create a project and enable the [Google Play Android Developer API](https://console.cloud.google.com/apis/library/androidpublisher.googleapis.com). Under **IAM & Admin > Service Accounts** create an account with no roles. Open it, then **Keys > Add key > Create new key > JSON**. Save the file as `~/burnout-signing/play.json`.
5. In Play Console open **Users and permissions > Invite new users**. Enter the service account's email address. Under **App permissions** add Burnout with **View app information** and **Release apps to testing tracks**.
6. In **Testing > Internal testing > Testers** create an email list with yourself on it. In **Testing > Closed testing > Alpha > Manage track** choose the countries and testers. Every build goes to both. Google reviews closed releases, so they arrive later. Someone in both tests gets the internal one.

### 4. Apple

1. Join the [Apple Developer Program](https://developer.apple.com/programs/enroll/) ($99 a year).
2. In [Identifiers](https://developer.apple.com/account/resources/identifiers/list) register:
   - an **App Group** `group.dev.spwnd.burnout`
   - an **App ID** `dev.spwnd.burnout` with **App Groups** and **HealthKit**
   - an **App ID** `dev.spwnd.burnout.widget` with **App Groups**

   For both App IDs, open App Groups > **Configure** and select the group.
3. Run `scripts/signing.sh apple`. In [Certificates](https://developer.apple.com/account/resources/certificates/add) choose **Apple Distribution** and upload `~/burnout-signing/apple.certSigningRequest`. Download the certificate and run `scripts/signing.sh apple ~/Downloads/distribution.cer`.
4. In [Profiles](https://developer.apple.com/account/resources/profiles/add) make two **App Store Connect** distribution profiles with that certificate, one per App ID. Save them as `~/burnout-signing/app.mobileprovision` and `~/burnout-signing/widget.mobileprovision`.
5. In [App Store Connect](https://appstoreconnect.apple.com/apps) choose **+ > New App**, iOS, bundle ID `dev.spwnd.burnout`. The name must be unused on the App Store.
6. Under **Users and Access > Integrations > App Store Connect API > Team Keys** generate a key with the **App Manager** role. Download `AuthKey_....p8` into `~/burnout-signing`. Apple offers the download once. Note the Issuer ID above the list.
7. In the app's **TestFlight** tab press **+** beside **Internal Testing**, create a group with **Enable automatic distribution** on, and add yourself.
8. For testers outside your team, press **+** beside **External Testing** and name the group **Burnout External**. Fill in **Test Information** with a feedback address, a review contact and the [review login](#review-accounts-and-future-payments). Invite people by email or turn on the public link.

### 5. Save the secrets and send the first build

1. Run `scripts/signing.sh upload`. It checks the files, saves them as GitHub secrets and asks for the Issuer ID.
2. `git switch main && git pull && git tag v1.0.0 && git push origin v1.0.0`, then follow [the run](../../../actions/workflows/release.yml).
3. **iPhone:** when processing ends, TestFlight on your phone offers the build.
4. **Android, first time only:** the upload step fails until Google has seen one build. Download `signed-android` from the run, open **Testing > Internal testing > Create new release**, upload `Burnout.aab`, then **Next** and **Save and publish**. Open the tester link on your phone. Always use the file from GitHub: a locally built one has a build number so high that later builds are refused.
5. `gh variable set PLAY_RELEASE_STATUS --body completed`. From now on every build reaches the testers by itself. If a run says *Only releases with status draft may be created on draft app*, Google still counts the app as a draft. Set the variable to `draft`, publish each release with a click in Play Console, and switch back once the app has passed its first review.

### Every time after that

| To send | Do this |
| --- | --- |
| A store build | `scripts/set-version.sh 1.1.0`, merge to main, `git tag v1.1.0 && git push origin v1.1.0` |
| An over-the-air update | merge to main, `git tag -a ui-v1.1.1 -m "What changed"` and `git push origin ui-v1.1.1` |

Raise the **last** number for over-the-air updates and the **middle** one for store builds, so a store build is always newer than the updates before it. Both tags run all checks first, and both [update the server](#automatic-server-releases). The first production release still needs the store forms below. A personal Play account created after November 13, 2023 also needs [12 testers in a closed test for 14 days](https://support.google.com/googleplay/android-developer/answer/14151465).

## Deploy the account service first

Skip deployment for an edition without accounts. For a connected build, keep the API compatible with already installed clients. The server drops fields it does not know. Until it runs a version that knows `body`, phones keep body details and weigh-ins to themselves and send them again on every sync. Rolling it back to 1.2.0 has the same effect. The [backend guide](BACKEND.md) has the deployment commands and recovery procedure. One server with Docker Compose is enough to start. The steps below describe the larger Kubernetes setup.

1. Choose the hosting region and backup lifetime. Provision a dedicated PostgreSQL 17 database with encrypted storage and backups. Use verified TLS (`sslmode=verify-full`). Create an owner for migrations and an unprivileged `burnout_app` login for the service. Rehearse a restore that invalidates sessions and reapplies deletions.
2. Build [the server image](../server/Dockerfile). Pin an immutable version in the [production overlay](../deploy/overlays/production). Configure the ingress hostname, TLS certificate (`burnout-tls`), private network rules and exact `TRUSTED_PROXIES` count. Expose the API over HTTPS only. Keep metrics private. Disable logging of bodies, headers, query strings and SQL parameters at every layer.
3. Provision [the two Secrets](../deploy/overlays/production/secrets.example.yaml) from a secret manager. Put the owner’s `DATABASE_URL` in `burnout-migrator` and the runtime login’s `DATABASE_URL` in `burnout-runtime`. Keep all provider credentials on the server. The app needs only the public origin.
4. For estimates, create a funded OpenRouter account and a limited key. Enforce ZDR across all model groups and choose **ZDR only** where available, exclude Safety Retention and disable prompt and response logging, training and data sharing. [OpenRouter’s per-request flag follows the account settings](https://openrouter.ai/docs/guides/features/zdr). Set `OPENROUTER_API_KEY` in the runtime Secret. Check that `OPENROUTER_MODEL` supports images, tools and strict structured output on an eligible route. Confirm the Azure Luna endpoint excludes safety retention and review Parallel’s separate search retention terms. Set a budget and `ESTIMATES_DAILY_LIMIT`. Leave the key unset to disable inference. Keep the privacy restrictions if no route is available.
5. For sign-in, verify your domain at Resend and create a key that may only send. Add `RESEND_API_KEY` and `EMAIL_FROM` to the runtime Secret. Nobody can sign in without them. Check delivery with a disposable account.
6. Review the rendered overlay and apply it as described in [Production](BACKEND.md#production). The init container runs migrations before serving. Check `/readyz` and `/v1/config`, then sign in, sync two devices and delete a disposable account. Check a real estimate with synthetic input and confirm the provider settings and log contents.

## Choose the service for both store builds

Set the repository Actions **variable** `BURNOUT_API_URL` before tagging. Use a canonical lowercase HTTPS origin such as `https://api.example.org`. An optional nondefault port is allowed. Omit credentials, paths (including `/v1`), query strings and fragments. A trailing slash is removed. A missing or invalid value stops the workflow before packaging.

Set it to exactly `none` to deliberately ship without accounts, sync or estimates. The workflow then passes an empty origin. Signed UI updates have separate configuration. Leave the two OTA variables unset for a completely offline edition.

The Rust host embeds the origin during Android packaging and during the iOS static library build. Changing the repository variable does not redirect installed clients. A new origin needs a store build. Pull requests have no dependency on this variable. The Android debug job uses the emulator’s test server.

## Build and distribution model

[CI](../.github/workflows/ci.yml) runs on pull requests and pushes to main except documentation-only changes. Formatting and linting, domain tests and the Wasm build run in parallel. Android and iOS download the same Trunk output. The ordinary build uses Cargo’s `ci` profile for the UI, tests and simulator library. One Android debug build produces separate arm64 and x86_64 APKs. Fresh emulator runners use the x86_64 debug and R8 release APKs. You can rerun those checks for two days before the APKs and signed test bundles expire. iOS builds one unsigned arm64 simulator app and checks that the extension was embedded. Forks need no signing credentials.

[Store release](../.github/workflows/release.yml) runs on `v*` tags or manual dispatch. It reuses the checks with a release UI, then builds both platforms in parallel by default. To retry one platform after a fix, run the workflow on main with `platform` set to `ios` or `android`. A new run gives the corrected build a new build number. The Android job signs an AAB and a universal APK. The Mac job builds an arm64 device archive, signs both targets and exports an IPA. Download the `signed-android` and `signed-ios` artifacts from the workflow run. A credentialed job can upload to its testing service independently of the other platform. The mobile builds stay on their test tracks.

The jobs name the GitHub environments `release` and `ota`. Repository secrets work with them on every plan, and `scripts/signing.sh upload` uses those. On GitHub Pro you can move the secrets into the environments and allow only `v*` and `ui-v*` tags. A private repository cannot require reviewers below Enterprise. Base64 is only a transport encoding. Keep `~/burnout-signing` in a separate access-controlled backup.

### Automatic server releases

Every release updates the server, whichever number it raises. For a `vX.Y.Z` tag on main this happens after **both** mobile jobs succeed. For an over-the-air update it happens after the checks and **before** the new interface is published, so phones never get an interface the server cannot answer. If the server fails to deploy, the interface is not published.

[The release job](../.github/scripts/deploy-release.sh) fast-forwards `deploy/migrations` to the released commit. Kubeify’s GitHub App pulls that commit and runs the migration hook. Only a successful `kubeify/burnout/production/migrate` status from `spwnd-coolify[bot]` lets the workflow advance `deploy/production`. It then waits for the server status and checks the public website, readiness and API configuration. Manual store builds and ordinary pushes to main do not advance either branch.

Keep both deployment branches for this workflow. A direct push to either triggers its Kubeify deployment, so never push to them by hand after setup. For a failure, check the Kubeify deployment and GitHub App delivery. Retry the affected deployment at the same commit in Kubeify, then rerun the failed release job after it succeeds. The workflow reuses the commit status on a retry. It will not rewind either branch. See [Kubeify setup](BACKEND.md#deploy-behind-kubeifys-reverse-proxy).

### Signing secrets

| Name | How to obtain it |
| --- | --- |
| `ANDROID_KEYSTORE_BASE64` | Base64 of the upload keystore from `scripts/signing.sh android` |
| `ANDROID_KEYSTORE_PASSWORD` | Password set when creating that keystore |
| `ANDROID_KEY_ALIAS` | Alias chosen for the upload key, e.g. `burnout-upload` |
| `ANDROID_KEY_PASSWORD` | Private key password, which can match the keystore password |
| `APPLE_TEAM_ID` | Team ID from Apple Developer membership details |
| `IOS_DISTRIBUTION_P12_BASE64` | Base64 of the Apple Distribution identity exported with its private key |
| `IOS_DISTRIBUTION_P12_PASSWORD` | Nonempty password chosen when exporting the P12 |
| `IOS_APP_PROFILE_BASE64` | Base64 of the app’s App Store Connect distribution profile |
| `IOS_WIDGET_PROFILE_BASE64` | Base64 of the widget’s separate App Store Connect distribution profile |

### Optional testing uploads

| Name | How to obtain it |
| --- | --- |
| `PLAY_SERVICE_ACCOUNT_JSON` | Entire raw JSON service account key from Google Cloud, after granting app-specific testing access in Play Console |
| `ASC_ISSUER_ID` | Issuer ID under App Store Connect → Users and Access → Integrations → App Store Connect API |
| `ASC_KEY_ID` | ID of a team API key with permission to upload builds |
| `ASC_PRIVATE_KEY_BASE64` | Base64 of that key’s one-time `AuthKey_…p8` download |

The variables `PLAY_RELEASE_STATUS` (`draft` unless set to `completed`) and `ANDROID_BUILD_OFFSET` (added to the run number) adjust the Play upload. Omit the Play secret to skip it. Omit all three ASC secrets to skip TestFlight. Supply all three together to enable it. A missing signing secret fails its platform job.

### Optional UI updates

Leave repository variables `BURNOUT_OTA_URL` and `BURNOUT_OTA_PUBKEY` unset to disable updates. If enabled, set them to the HTTPS manifest address and hex public key respectively. Publishing needs the secrets `BURNOUT_OTA_PRIVATE_KEY` (hex seed) and `BURNOUT_OTA_UPLOAD_TOKEN` (the server's `OTA_UPLOAD_TOKEN`). [OTA policy and setup](OTA.md) covers key generation, allowed changes and recovery.

## Android and Google Play

1. Register and verify a Google Play developer account, accept current agreements and create the Burnout listing. Set up a monitored developer contact and public support page. Reserve the package with the first signed bundle. Enroll in Play App Signing and keep its app signing key distinct from your upload key.
2. Back up the upload key from `scripts/signing.sh android`. Google can replace a lost upload key, but only after a support request.
3. The workflow signs after Gradle finishes, then verifies both artifacts. The separately signed APK uses the upload key. If Google signs the Play install with a different key, these installs cannot update each other directly. Back up a log before changing installations.
4. Under **App content**, complete app access (provide the review login for restricted features), ads (none), age rating, target audience, privacy policy and [Health apps declaration](https://support.google.com/googleplay/android-developer/answer/14738291). Select **Activity and Fitness** and **Nutrition and Weight Management**. Describe workouts, the food diary, optional estimates and the Health Connect comparison. Complete the Health Connect permissions declaration with the merged release manifest, public policy and requested demonstration. Show how users opt in, see readings in day detail and revoke access. Do not request write, background or extended-history access. In the store description, say that Burnout is not a medical device and that people should ask a professional for medical advice. [Google requires this](https://support.google.com/googleplay/android-developer/answer/16679511) of health apps without medical approval.
5. Check any account-specific closed testing and production access requirements in Play Console.
6. Check the release on a physical device, including the Health Connect rationale, partial permissions, local timer with the app backgrounded, file import and both widgets. Review the pre-launch report and Play-generated APKs before rollout.

| Read permission after `android.permission.health.` | User-facing reason |
| --- | --- |
| `READ_HEART_RATE` | Display heart rate range, average and samples during a workout |
| `READ_RESTING_HEART_RATE` | Show a resting value for comparison when present |
| `READ_ACTIVE_CALORIES_BURNED` | Show active energy over the logged interval |
| `READ_EXERCISE` | Show exercise time recorded by a connected source |
| `READ_STEPS` | Show today’s steps and the usual number under Activity |

### Native libraries and 16 KB pages

The release uses NDK r29 and recent Android Gradle Plugin packaging. The signing script checks for all four ABIs, verifies 64-bit ELF LOAD alignment in the AAB and APK, and runs `zipalign -c -P 16 4` on the signed APK. Check [Android’s 16 KB guide](https://developer.android.com/guide/practices/page-sizes) when changing any native library. Run `bundletool dump config --bundle=Burnout.aab` and confirm `PAGE_ALIGNMENT_16K`. On a 16 KB test device, confirm `adb shell getconf PAGE_SIZE` returns `16384`, install a Play-generated build and exercise startup, storage and the WebView. An aligned standalone APK alone cannot verify Play delivery.

## Apple and TestFlight

1. HealthKit belongs to the app only. No clinical records, background delivery, remote push or HealthKit writes are needed.
2. CI installs the certificate in a temporary keychain and checks each profile's team, app identifier and entitlements before archiving. The keychain and installed profiles are removed on exit. A CI check imports signing files made with OpenSSL, so they do not need a Mac.
3. Certificates and profiles last one year. Make both again after changing capabilities or renewing the certificate, then run `scripts/signing.sh upload`.
4. For development on a device, generate the Xcode project as in the README. Use development provisioning for both targets and select the same team. Verify Apple Health with partial or absent data, export on iPad, cancellation in Files, rest notifications, widget refresh at midnight and Lock Screen display. The simulator build cannot establish this behavior.
5. Internal TestFlight testers need no review. The `testflight` job waits for Apple to process the build, adds it to **Burnout External** and submits it for Beta App Review. The first paragraph of the release commit becomes **What to Test**. Testers are notified once Apple approves. Keep `REVIEW_EMAIL` and `REVIEW_CODE` set on the server while external testing runs. If the job fails, nothing else is held up. Re-run it on its own.

### Encryption and privacy manifests

The iPhone app uses the TLS built into iOS for its connections. It also uses SHA-256 for integrity and Ed25519 to verify update signatures. Neither encrypts anything. The app therefore sets `ITSAppUsesNonExemptEncryption` to **NO**, and builds reach TestFlight without a question each time. This is your declaration as the publisher, so check it against [Apple’s key definition](https://developer.apple.com/documentation/bundleresources/information-property-list/itsappusesnonexemptencryption) and [documentation table](https://developer.apple.com/help/app-store-connect/reference/app-information/export-compliance-documentation-for-encryption/). Adding a library with its own encryption, such as `rustls`, to the iOS build changes the answer.

Inspect Xcode’s privacy report for the actual archive and SDKs. Both manifests declare App Group preferences. The app also declares local preferences, app-container and picker file metadata and elapsed-time measurement. Reconcile [required reasons](https://developer.apple.com/documentation/bundleresources/app-privacy-configuration/nsprivacyaccessedapitypes/nsprivacyaccessedapitypereasons) with each release.

## Privacy, deletion and review access

The [website](../README.md#website) publishes [the privacy policy](PRIVACY.md) at `/privacy/` and the [terms](TERMS.md) at `/terms/`. Fill in the operator, contact, hosting region and maximum backup lifetime. Link it from both store listings and the app. Confirm that the in-app explanation covers sync of saved meal text. A successful estimate adds a diary entry automatically.

**Before enabling estimates**, show what will go to OpenRouter, its model provider and Parallel search when the user sends a meal. Get explicit permission before sending text or images. Include the text-only route and restored preferences. Allow refusal and manual entry. Camera permission alone cannot cover third-party AI processing. See [Apple guidelines 5.1.1 and 5.1.2](https://developer.apple.com/app-store/review/guidelines/#privacy) and [Google Play User Data](https://support.google.com/googleplay/android-developer/answer/10144311?hl=en).

### Store forms for the connected edition

Use [Apple’s App Privacy definitions](https://developer.apple.com/app-store/app-privacy-details/) and [Google’s Data safety definitions](https://support.google.com/googleplay/android-developer/answer/10787469?hl=en). Include optional accounts even though guest mode works. Reconcile all live versions, processors, logs and SDKs with these answers.

| Data and purpose | App Store Connect | Play Console |
| --- | --- | --- |
| Email, account ID, login and recovery | Email Address and User ID | Personal info → Email address and User IDs. Account management and security. Select **Other** for account creation: an emailed code, no password. |
| First and last name, optional | Name | Personal info → Name. Optional. App functionality and account management. |
| Workouts, food diary, nutrients, goals, height, weight, birth year and sex | Fitness and Health | Health and fitness → Fitness info and Health info. App functionality. |
| Notes, custom moves, figures, saved meal descriptions and preferences | Other User Content | App activity → Other user-generated content. App functionality. |
| Account-linked daily estimate use to enforce limits | Product Interaction | App activity → App interactions. App functionality and abuse prevention. |
| Rough location, optional, sent with an estimate | Coarse Location, not linked, unless every processor uses it solely to answer the live request and retains no copy | Location → Approximate location. Optional. Mark ephemeral only if every hop processes in memory for this request alone. App functionality. |
| Optional photo sent for an estimate | Omit Photos or Videos only if every processor uses it solely to answer the live request and retains no copy | Declare Photos under Photos and videos. Mark ephemeral only if every hop processes in memory for this request alone. App functionality. |

- **Apple** — Mark retained account data linked to the user for App Functionality. No tracking. The app [privacy manifest](../src-tauri/gen/apple/burnout-app_iOS/PrivacyInfo.xcprivacy) reflects those categories. The widget declares no collection. The offline store job removes the account categories. Verify Xcode’s report against the final configuration.
- **Google** — Declare collection, optional when the user can stay a guest, and encryption in transit after verifying every endpoint. Include ephemeral transmissions. Saved food text and results persist through sync. Treat transfers to hosting, mail, OpenRouter and model providers as exempt from sharing only where contracts and practice meet the service provider definition or another stated exception. Otherwise disclose sharing. Never assume that zero retention establishes this exemption.
- **Both** — HealthKit and Health Connect readings are processed locally. The health and fitness declarations above cover user-entered and synced data. Audit infrastructure logs, IP-derived abuse counters, support channels, API diagnostics and any OTA host separately. Update the answers and manifests for any further retained data or independent processor use.

### Camera, photos, location and health

On iOS, verify the [camera and HealthKit prompts](../src-tauri/gen/apple/burnout-app_iOS/Info.plist). The camera is for a meal estimate. The file chooser grants the selected image. No full library or write access is needed. On Android the [manifest](../src-tauri/gen/android/app/src/main/AndroidManifest.xml) queries the system camera intent. Check the merged manifest has no direct camera, broad media or storage permission. The [Health Connect rationale](../crates/plugin/android/src/main/java/dev/spwnd/burnout/plugin/Health.kt) explains five optional reads. Location uses only `ACCESS_COARSE_LOCATION` on Android and reduced accuracy while in use on iOS. The prompt follows the in-app explanation. Check refusal, and that a meal is still estimated after access is revoked in system settings. Check capture, selection, cancellation and refusal on both platforms. Verify manual entry works after refusal.

Review the iOS backup policy against [Apple guideline 5.1.3(ii)](https://developer.apple.com/app-store/review/guidelines/#health-and-health-research). Apple restricts storing personal health information in iCloud. The app saves no HealthKit readings. Its user-entered diaries are eligible for system backup. Check whether those files need exclusion before submission.

### Account deletion

Keep **You → your email → Delete account → Delete my account** available in the app. Verify the emailed code and removal from the live service and this device. Explain how to export first. Revoking sessions leaves local copies on other devices. See [Apple’s account deletion guidance](https://developer.apple.com/support/offering-account-deletion-in-your-app/).

Put `https://YOUR-SERVER/privacy/#export-sign-out-and-delete` in Play Console’s Data safety form as the **public deletion page**. Name Burnout and its developer. Provide a working request form or monitored email link that works without reinstalling the app. Explain identity verification, what is deleted, timing, backup retention and any exceptions. Never ask for a sign-in code. Assign an operator to verify requests, complete erasure and confirm the result. The service’s authenticated `DELETE /v1/me` endpoint alone does not provide this page. See [Google’s account deletion requirements](https://support.google.com/googleplay/android-developer/answer/13327111?hl=en).

### Review accounts and future payments

Reviewers cannot read your email. Set `REVIEW_EMAIL` and `REVIEW_CODE` on the server, sign in with them once and add sample data. That address then always accepts that code. Remove both after review. Grant estimates from a protected operator shell with the owner database credential. For example, run `burnout-server grant reviewer@example.org estimates --days 30`. Keep access and quota available throughout review. Supply the address and code privately in App Review notes and Play Console **App access**. Describe guest mode, the estimate and permission flows, deletion, and the absence of a purchase flow. Mention that deleting this account is fine: signing in again creates it anew. Revoke the grant after review.

Estimates are gated by a server grant. There is no checkout. For a future digital sale, plan a store release with [Apple In-App Purchase](https://developer.apple.com/app-store/review/guidelines/#in-app-purchase) and [Google Play Billing](https://support.google.com/googleplay/android-developer/answer/9858738?hl=en). Review any applicable regional exceptions before relying on one. Implement purchase verification and restoration. Verify [App Store Server Notifications](https://developer.apple.com/documentation/appstoreservernotifications) and [Play real-time developer notifications](https://developer.android.com/google/play/billing/rtdn-reference). Fetch authoritative purchase status, map it to the account and reconcile renewals, expiry, refunds and revocation. Apply idempotent grants, extensions and revocations per source through [entitlements](../server/src/entitlements.rs). Update the forms and policy for purchase data.

## First release checklist

- [ ] Confirm the deployed API, TLS, sign-in emails, provider privacy settings, quota, retention and restore procedure. Set `BURNOUT_API_URL` or explicitly choose `none`. Check the installed builds use the intended service.
- [ ] Set the version with `scripts/set-version.sh`. The workflow refuses a tag that differs. A new run gives a new build number. Re-running an old one does not.
- [ ] Confirm CI and server checks. Exercise signed builds on devices. Cover offline launch, v1 migration, two-device edits, manual food, estimates, permissions, sign-out, deletion and export. Include widgets at midnight, background rest and Android 16 KB delivery.
- [ ] Verify public privacy and deletion links, in-app disclosures, explicit AI consent, store forms, health declarations, review accounts and current SDK requirements. Check icons, screenshots, accessibility and support contacts.
- [ ] Protect environments, confirm encryption classification, record the OTA decision and back up signing material. Omit optional upload secrets for an artifacts-only run.
- [ ] Check upgrades in TestFlight and Play internal testing. Submit through each console. Stage rollout and retain a known-good revision compatible with the deployed database.
