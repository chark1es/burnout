# Burnout

Burnout is a local-first workout log for beginners on iPhone, iPad and Android. Pick an exercise, enter what you did and tap **Log set**. The rest timer starts automatically. Next time, the same exercise remembers its rest time and last set.

A day with one set counts toward your streak. The calendar shows how many sets you logged, including bodyweight exercises. You can allow up to three rest days between workouts, edit a movement demo, add a widget or move your log to another device with a JSON backup. Logging works offline without an account. Apple Health and Health Connect are optional and read-only.

[Walk through a first workout](docs/USER_STORY.md) · [Privacy](docs/PRIVACY.md) · [Backup format](docs/DATA_FORMAT.md)

## Preview in a browser

Install current stable Rust with rustup and [Trunk 0.22.3](https://github.com/trunk-rs/trunk/releases/tag/v0.22.3). A prebuilt Trunk binary on your PATH is enough. From the repository root run

```sh
rustup target add wasm32-unknown-unknown
cd crates/ui
trunk serve --open
```

Open [localhost:8080](http://localhost:8080) for a persistent local log, [sample history](http://localhost:8080/?demo=1) to explore a populated calendar or [an empty preview](http://localhost:8080/?demo=empty) to repeat onboarding. Demo URLs reset on reload. The browser uses local storage and file downloads. Use a native build to check health permissions, background reminders, haptics, widgets and signed updates.

## Run on mobile

Install the [Tauri mobile prerequisites](https://v2.tauri.app/start/prerequisites/) and [Tauri CLI 2.13.1](https://github.com/tauri-apps/tauri/releases/tag/tauri-cli-v2.13.1) as `cargo-tauri` on PATH. Both platform projects are checked in. Run the commands from the repository root. Tauri runs Trunk before packaging.

**Android 8 or later** uses JDK 21, Android SDK 37, Build Tools 37.0.0 and NDK 29.0.14206865. Set `JAVA_HOME` and `ANDROID_HOME` for your installation. For an arm64 phone with USB debugging enabled, run

```sh
export NDK_HOME="$ANDROID_HOME/ndk/29.0.14206865"
rustup target add aarch64-linux-android
cargo tauri android build --debug --apk --target aarch64
adb install -r src-tauri/gen/android/app/build/outputs/apk/universal/debug/*.apk
```

**iOS 15 or later** requires macOS, Xcode and XcodeGen. The Lock Screen widget requires iOS 16. On Apple silicon, generate the project from the checked-in specification and build the simulator target

```sh
brew install xcodegen
rustup target add aarch64-apple-ios-sim aarch64-apple-ios
(cd src-tauri/gen/apple && xcodegen generate)
cargo tauri ios build --debug --target aarch64-sim --no-sign
```

For a physical iPhone, configure both identifiers and profiles as described in [Releasing](docs/RELEASING.md). Keep changes in [project.yml](src-tauri/gen/apple/project.yml) and the checked-in sources. Regeneration replaces the generated Xcode project.

## Where things live

| Path | Responsibility |
| --- | --- |
| [crates/core](crates/core) | Workout state, time, streaks, history, validation, backup and widget data |
| [crates/anim](crates/anim) and [crates/anim-ui](crates/anim-ui) | Pose interpolation, movement demos, SVG player and editor |
| [crates/ui](crates/ui) | Leptos CSR screens, bundled fonts and the browser/native bridge |
| [crates/plugin](crates/plugin) | Tauri mobile bridge plus Kotlin and Swift system integrations |
| [src-tauri](src-tauri) | Rust host, local files, signed UI updates and platform projects |
| [crates/ota-tool](crates/ota-tool) | Update key generation, packaging and signing |

## Checks

```sh
cargo fmt --all -- --check
cargo test --locked -p burnout-core -p burnout-anim -p burnout-ota-tool
(cd crates/ui && trunk build --locked --release --public-url ./)
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked -p burnout-app --lib
```

The last two commands need the host's desktop build prerequisites and a built UI. [CI](.github/workflows/ci.yml) also packages an Android APK and an iOS simulator app with its extension. Store signing and over-the-air updates are separate workflows. No credentials are required for a pull request.

Chromium checks the [first workout](docs/USER_STORY.md), editor and backups at two phone sizes. Android emulator jobs check reminders, Back navigation, signed update rollback and the R8 release build. CI keeps screenshots and Android logs for seven days.

Read the [architecture contract](docs/ARCHITECTURE.md), [assumptions](docs/ASSUMPTIONS.md), [release guide](docs/RELEASING.md) and [update policy](docs/OTA.md) before changing storage, permissions or distribution.
