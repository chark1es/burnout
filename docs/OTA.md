# Signed interface updates

**Leave updates disabled for a store build unless the release owner has reviewed both the delivery mechanism and the proposed changes.** An empty `BURNOUT_OTA_URL` or `BURNOUT_OTA_PUBKEY` disables the updater at build time. The bundled UI always works offline.

## Host compatibility

The current app embeds **host API 4** and requires **data schema 2**. These numbers are independent of the app version and the service’s `/v1/` HTTP routes. Host API 2 added the account and sync bridge. Host API 3 adds emailed codes and crash-safe imports. Host API 4 adds the rough location and step readings. Schema 2 adds the food diary and new preferences. The [publish workflow](../.github/workflows/ota.yml) reads both numbers from the source it publishes. A version 1 host needs a store upgrade to migrate its data and gain the new commands.

The account origin `BURNOUT_API_URL` is compiled into each native host. An OTA bundle cannot add an origin to an offline build or change the trusted service. Keep the service compatible with supported hosts. A server maintenance deployment with unchanged client behavior goes through the [backend rollout](BACKEND.md#production) and needs no UI bundle. On Kubeify, the next release of either kind brings it along.

## What to ship where

| Proposed change | Route | Reason |
| --- | --- | --- |
| Existing copy, translation, spacing, contrast, local font or illustration | OTA candidate, subject to the bundle check below | Same capabilities, data handling and user journey |
| A visual bug fix with identical behavior | Review the actual diff and packaged bytes | A small Rust source change can replace the entire Wasm module |
| WebAssembly or JavaScript changes, including a “small” logic fix | Store by default | Neither store explicitly approves this particular WebView and native bridge arrangement |
| New screen, feature, exercise workflow, streak rule, payment or remote feature switch | Store | Changes functionality, even if implemented entirely in the WebView |
| Account creation, record sync, food logging, AI estimates, new data recipients or purchase flows | Store | These affect functionality, consent or collection. Do not activate them through a remote switch. |
| New schema, migrations, new host API, permission, SDK, privacy practice or health use | Store | Changes compatibility or the scope of consent and review |
| Swift, Kotlin, native Rust, shared library, extension, entitlement, app icon, embedded key, account origin or manifest URL | Store | Part of the installed, signed app |

Burnout distributes **a whole Trunk build**, including JavaScript and Wasm. There is no separate content-only channel. For a presentation-only update, compare the unpacked executable assets and inline scripts with the approved build, review the source and keep the comparison with the release record. Even redistributing identical executable bytes in a replacement bundle is a judgment call. A stricter approach is to leave this channel off and use store builds throughout. A valid signature proves who published the bytes. It cannot establish store approval.

### Policy basis

Checked December 29, 2026. Recheck the current policies and signed agreements at submission.

- [App Review Guidelines 2.5.2](https://developer.apple.com/app-store/review/guidelines/#software-requirements) requires a self-contained app and restricts downloaded code that introduces or changes features or functionality. The educational programming exception does not fit this app.
- [Apple Developer Program License Agreement §3.3.1(B)–(C)](https://developer.apple.com/support/terms/apple-developer-program-license-agreement/) restricts executable downloads. The interpreted-code provision depends on preserving the advertised purpose and platform security and avoiding a storefront for other apps. Additional features generally require Apple’s distribution channels or prior approval. Meeting the purpose test alone does not satisfy App Review.
- [Google Play Device and Network Abuse](https://support.google.com/googleplay/android-developer/answer/16559646?hl=en) bars independent app updates and external executable downloads. It describes an exception for VM or interpreted code with indirect Android API access, such as JavaScript in a WebView. Runtime code must still follow every Play policy. Trusted origins, constrained native commands and signed content matter when a WebView exposes a bridge.

WebAssembly can be compiled by a WebView engine. Neither text names this package format as an approved exception. The table is a conservative project decision. Explain the updater and test path to reviewers, and use a store release whenever the classification is uncertain.

## Configure a channel

1. Run `scripts/signing.sh updates`. It makes the signing key and an upload token in `~/burnout-signing`. Back both up offline.
2. Set `OTA_UPLOAD_TOKEN` in the [server's](BACKEND.md) environment to that token. The server then hosts updates at `/updates/`. It never holds the signing key, so someone who breaks into it still cannot ship code to phones.
3. Set the repository variable `BURNOUT_OTA_URL` to `https://YOUR-SERVER/updates/manifest.json`, then run `scripts/signing.sh upload` to save the key, token and public key. The store build compiles the address and public key into the app. Changing either needs a store update.
4. Publish from a commit on main: `git tag -a ui-v1.0.1 -m "Clearer calendar labels"`, then `git push origin ui-v1.0.1`. The message becomes the notes people see.

The workflow runs all checks, [updates the server](RELEASING.md#automatic-server-releases) to the same commit, then signs and publishes the exact files they tested. It refuses a version that is not above both the app's own version and the last published one, uploads the bundle first, compares the public download byte for byte and replaces the manifest last. If it fails halfway, re-run it. **Actions > Publish UI update > Run workflow** does the same without a tag.

Any static host works instead of the server if it offers public GET and bearer-authenticated PUT, rejects overwriting a ZIP with `If-None-Match: *` and answers 404 while there is no manifest.

To package locally without uploading, first build the release UI as in the README. Then run

```sh
cargo run --locked -p burnout-ota-tool -- pack "$HOME/burnout-signing/ota.key" \
  crates/ui/dist artifacts/ota 1.0.1 4 2 \
  https://api.example.org/updates/bundle-1.0.1.zip "Clearer calendar labels"
```

## What happens on a phone

The host verifies the Ed25519 signature over compact JSON in the [tool’s field order](../crates/ota-tool/src/lib.rs), checks version and compatibility, and checks the ZIP against the signed SHA-256 digest. The manifest cap is 64 KiB. ZIP limits are 24 MiB compressed, 64 MiB expanded and 512 files. Assets are read in memory. An incompatible update reports that a store release is needed.

With automatic updates enabled, Burnout checks at startup, on return to the foreground and when connectivity returns. Successful checks suppress repeats for one minute. A downloaded update stays available under **Updates and about**.

A verified bundle takes effect at the next cold launch. On iOS hosts that advertise `ota_apply`, **Open now** rechecks the staged bundle and reloads the interface without quitting the app. Finish workouts and meal drafts and let saves complete first. Older iOS hosts need a full relaunch from the app switcher.

Opening an update counts as a launch. If it twice fails to signal `ota_ready`, the following launch falls back to the previous working interface or the bundled copy. The failed version stays blocked. Publish a corrected build with a higher version, even when restoring old content. Removing the manifest alone cannot recall an installed update. A newer embedded version supersedes older downloads. If a key is compromised, stop publishing, revoke the origin token and ship a replacement key and safe embedded version through the stores.
