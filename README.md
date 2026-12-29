# Burnout

Burnout is a workout log and food diary for beginners on iPhone, iPad and Android. Both work offline without an account.

- **Train** shows each move, remembers your last set and starts a rest timer. One set makes a workout day. You can take two rest days between workouts by default. Edit the movement demo or put your streak on a widget.
- **Food** records meals, calories and nutrients by day. Enter values yourself or, if your account has access, ask for an estimate from a description or photo. You can correct the result.
- **You** has preferences, export and import, and optional sign-in for sync across devices. Apple Health and Health Connect are read-only. Readings stay on the device.

The Rust service connects to PostgreSQL and sends estimate requests through OpenRouter. Access is granted on the server. There is no purchase flow.

[Walkthrough](docs/USER_STORY.md) · [Privacy](docs/PRIVACY.md) · [Backup format](docs/DATA_FORMAT.md) · [Service guide](docs/BACKEND.md)

## Preview in a browser

Install stable Rust with rustup and put [Trunk 0.22.3](https://github.com/trunk-rs/trunk/releases/tag/v0.22.3) on your PATH. From the repository root run

```sh
rustup target add wasm32-unknown-unknown
cd crates/ui
trunk serve --open
```

Open [localhost:8090](http://localhost:8090/) for a log stored in this browser. Try [a sample account with history](http://localhost:8090/?demo=1) or [empty onboarding](http://localhost:8090/?demo=empty). The demo URLs use sample replies and need no service. Use a native build for health permissions, reminders, haptics, widgets and signed updates.

## Run the app and service locally

With Docker Compose v2 installed, run this in a second terminal at the repository root.

```sh
docker compose up --build
```

Wait for the [readiness check](http://127.0.0.1:8080/readyz) to succeed. Reload [localhost:8090](http://localhost:8090/) without a demo query and create an account. [Trunk](crates/ui/Trunk.toml) proxies `/v1/` to the API on port 8080. Keep the page and API on one origin. Use a local HTTPS proxy if the browser blocks Secure cookies on localhost.

Compose starts PostgreSQL 17, migrations, the API and a fake estimate provider. Use only local sample data. No OpenRouter key is needed. Grant access to the account you just made, then reload.

```sh
docker compose run --rm migrate grant person@example.org estimates --days 30
```

Replace `person@example.org` with the registered address. Run `docker compose down` to stop the services. The database volume persists. Keep this stack on loopback. Its passwords are public development values.

## Run on mobile

Install the [Tauri mobile prerequisites](https://v2.tauri.app/start/prerequisites/) and [Tauri CLI 2.13.1](https://github.com/tauri-apps/tauri/releases/tag/tauri-cli-v2.13.1) as `cargo-tauri` on PATH. Both platform projects are checked in. Run the commands from the repository root. Tauri runs Trunk before packaging. Without a service URL the native app runs offline. For accounts, set the build-time environment variable `BURNOUT_API_URL` to your service’s HTTPS origin. The Android emulator can reach the local Compose API in debug builds with `BURNOUT_API_URL=http://10.0.2.2:8080`.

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
| [crates/core](crates/core) | Workouts, food, streaks, backup, validation, sync conflicts and widget data |
| [crates/api](crates/api) | Shared account, sync and nutrition request and response types |
| [crates/anim](crates/anim) and [crates/anim-ui](crates/anim-ui) | Pose interpolation, movement demos, SVG player and editor |
| [crates/ui](crates/ui) | Leptos CSR screens, bundled fonts and the browser/native bridge |
| [crates/plugin](crates/plugin) | Tauri mobile bridge plus Kotlin and Swift system integrations |
| [src-tauri](src-tauri) | Rust host, local files, account sessions, signed UI updates and platform projects |
| [crates/ota-tool](crates/ota-tool) | Update key generation, packaging and signing |
| [server](server) | Rust HTTP service, PostgreSQL migrations, account access and estimates |
| [deploy](deploy) and [compose.yaml](compose.yaml) | Kubernetes overlays, rollout checks and local development services |

## Checks

```sh
cargo fmt --all -- --check
cargo test --locked --profile ci -p burnout-core -p burnout-anim -p burnout-ota-tool -p burnout-ui -p burnout-anim-ui
(cd crates/ui && trunk build --locked --release --public-url ./)
cargo clippy --locked --workspace --all-targets -- -D warnings
cargo test --locked -p burnout-app -p tauri-plugin-burnout
```

The last two commands need desktop build prerequisites and the built UI. [App CI](.github/workflows/ci.yml) also runs browser and Android device flows and packages an unsigned iOS simulator app with its widget. Pull requests need no store credentials.

[Server CI](.github/workflows/server.yml) runs `cargo test --locked -p burnout-server -p burnout-api` against disposable PostgreSQL 17, builds the image and checks a Kubernetes rollout. Use its database setup and `TEST_ADMIN_URL` and `TEST_DATABASE_URL` only with a disposable database.

See the [redesign contract](docs/REDESIGN.md), [architecture](docs/ARCHITECTURE.md), [assumptions](docs/ASSUMPTIONS.md), [release guide](docs/RELEASING.md) and [update policy](docs/OTA.md).
