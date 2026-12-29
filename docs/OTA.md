# Signed interface updates

**Leave updates disabled for a store build unless the release owner has reviewed both the delivery mechanism and the proposed changes.** An empty `BURNOUT_OTA_URL` or `BURNOUT_OTA_PUBKEY` disables the updater at build time. The bundled UI always works offline.

## Host compatibility

The current app embeds **host API 2** and requires **data schema 2**. These numbers are independent of the app version and the service’s `/v1/` HTTP routes. Host API 2 adds the account and sync bridge. Schema 2 adds the food diary and new preferences. The [publish workflow](../.github/workflows/ota.yml) defaults to minimum host API 2 and exact schema 2. Keep both values for this UI. A version 1 host needs a store upgrade to migrate its data and gain the new commands.

The account origin `BURNOUT_API_URL` is compiled into each native host. An OTA bundle cannot add an origin to an offline build or change the trusted service. Keep the service compatible with supported hosts. A server maintenance deployment with unchanged client behavior goes through the [backend rollout](BACKEND.md#production) and needs no UI bundle.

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

1. On a trusted machine, run `cargo run --locked -p burnout-ota-tool -- keygen "$HOME/burnout-ota.key"`. Keep the generated file private and back it up offline. Its contents are the hex Ed25519 seed. The tool prints the public key.
2. Set repository **variables** `BURNOUT_OTA_PUBKEY` to the printed hex value and `BURNOUT_OTA_URL` to the full HTTPS address ending in `/manifest.json`. The mobile release workflow compiles them into the hosts. Use the same values for the OTA workflow. Rotating the embedded trust key or endpoint requires a store update.
3. Configure a static origin for public GET and authenticated PUT at that address and its sibling `bundle-VERSION.zip` paths. Require TLS, reject ZIP overwrites with `If-None-Match: *`, replace the manifest atomically, revalidate it on reads and avoid logging client identifiers. The publisher expects direct responses without redirects and immediate read-after-write. No update server or account is provisioned by this repo.
4. Protect the GitHub `ota` environment with review and trusted refs. Set `BURNOUT_OTA_PRIVATE_KEY` to the **file contents** and `BURNOUT_OTA_UPLOAD_TOKEN` to a scoped bearer token issued by the origin. Neither value goes into an app.
5. After reviewing the release, run [Publish UI update](../.github/workflows/ota.yml) on the approved ref. Supply a new numeric `major.minor.patch`, release notes, minimum host API and exact schema (both currently 2). Choose a version above the embedded UI and all previously published versions. The workflow checks the signing key, retains the signed pair as an artifact, uploads the ZIP, compares the public download byte-for-byte and publishes the manifest last.

To package locally without uploading, first build the release UI as in the README. Then run

```sh
cargo run --locked -p burnout-ota-tool -- pack "$HOME/burnout-ota.key" \
  crates/ui/dist artifacts/ota 1.0.1 2 2 \
  https://updates.example.org/bundle-1.0.1.zip "Clearer calendar labels"
```

## What happens on a phone

The host verifies the Ed25519 signature over compact JSON in the [tool’s field order](../crates/ota-tool/src/lib.rs), checks version and compatibility, and checks the ZIP against the signed SHA-256 digest. The manifest cap is 64 KiB. ZIP limits are 24 MiB compressed, 64 MiB expanded and 512 files. Assets are read in memory. An incompatible update reports that a store release is needed.

A verified bundle takes effect at the next launch. If it twice fails to signal `ota_ready`, the following launch falls back to the previous working interface or the bundled copy. The failed version stays blocked. Publish a corrected build with a higher version, even when restoring old content. Removing the manifest alone cannot recall an installed update. A newer embedded version supersedes older downloads. If a key is compromised, stop publishing, revoke the origin token and ship a replacement key and safe embedded version through the stores.
