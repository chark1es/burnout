# Implementation assumptions

## Accounts and sync

A guest can record workouts and food offline. The phone and browser each have their own log. One local log belongs to one person. Signing in can merge existing guest records into the account. Export first if you want a separate copy. A known sync owner prevents automatic uploads to a different account.

Native builds use a fixed service origin and protected session storage. The browser uses its own origin and a secure cookie. Account access and network availability are optional for logging. Sign-in requires access to the mailbox. Resend delivers an 8-digit code. Enter it on the device that requested it within 10 minutes. The first successful sign-in creates the account. Deletion requires a separate code requested while signed in.

Edits save locally first. Sync batches quick edits, pulls records by server revision and then pushes changes. It runs on sign-in, after edits or through **You → your email → Sync now**. Active workouts, health readings, health opt-in, update preference and onboarding status stay out of sync. The [wire format](DATA_FORMAT.md#account-sync) and [merge code](../crates/core/src/sync.rs) define the following rules.

- New records have distinct IDs. A fresh install adopts account preferences and changes to built-in moves. A local record that has not changed since the last sync takes the remote change or deletion.
- Concurrent workout changes merge by set ID against the previous synced version. Independent additions and edits survive. An edit beats a concurrent deletion. Deleting an unchanged set removes it. If both devices edit the same set, the device applying the conflict keeps its edit.
- That device also keeps edited workout details and other conflicting records, including an entire food entry or shared settings record. There is no timestamp tie-breaker. A changed record beats a concurrent deletion. A deletion marker prevents a stale, unchanged copy from returning. Dependencies may wait for a later page.
- Normal sign-out clears this device after a sync attempt. Unsent changes can be lost. Signing out everywhere revokes sessions and leaves local data in place. Account deletion removes live data and clears this device. See [Privacy](PRIVACY.md) for backups and other devices.

## Days, food and estimates

- A workout belongs to the local day it started, even across midnight. A day with one or more sets counts once. Empty days preserve a streak within the allowance but never add to it. Two rest days are allowed by default. A Monday workout followed by a Thursday workout keeps the streak. With no new workout it expires on Friday. Choose zero, one or two days under **You → Rest days in a streak**. Older logs can retain an allowance of three. Calendar intensity counts sets, including timed and bodyweight sets.
- Food belongs to the selected local calendar date. Today follows local midnight. New entries use the current time. Entries for a previous day use noon with the current UTC offset and a small ordering adjustment. The assigned time controls display order. Travel does not move saved entries between dates. Food never counts toward a streak.
- Manual entry is the default. Estimates need a network connection, a server grant and a configured provider. There is no payment integration. Successful results and clarification questions use the account’s UTC daily quota, 20 by default. A successful result adds an editable diary entry automatically. The model can guess portions incorrectly. The diary can retain typed details but never the photo.
- New installations follow the system appearance. Light and dark overrides sync. Figures are drawn in perspective from saved 2D poses. The [realistic mesh](BACKLOG.md) is deferred.

## Device behavior

- Rest starts at 90 seconds by default. Each exercise can override it. The timestamp drives the display, even after sleep. Notification delivery depends on permission and OS scheduling. A reminder may arrive late or silently. An unfinished session with sets is recovered or automatically closed after six hours of inactivity.
- Health is optional and read-only. A request covers the selected workout interval, up to seven days. A missing reading can mean a locked device, absent sensor data, a timeout or unavailable access. [HealthKit deliberately hides read decisions](https://developer.apple.com/documentation/healthkit/hkhealthstore/authorizationstatus%28for%3A%29). “Asked” describes the prompt only. Android needs [Health Connect availability](https://developer.android.com/health-and-fitness/health-connect/availability) in addition to the base app’s Android 8 minimum.
- The iOS chart uses at most 120 points from up to 10,000 heart samples. Heart statistics use the full query interval independently. Workout minutes use at most 256 overlapping sessions, capped by each session’s duration and overlap. Multiple sources may record the same activity. A ten-second query deadline returns whatever is available.
- The app and Home Screen widgets target iOS 15. The rectangular Lock Screen widget requires iOS 16. Apple silicon is the default development host. The widget looks up precomputed day keys in the current local time zone and displays the most recent 12 weeks on medium. Its forecast assumes no future workouts and falls back to zero after the final key. The OS schedules refreshes.
- The signed interface updater is optional. Store review, origin configuration, signing identities, contact channels, public privacy hosting and publication are the distributor’s responsibility. See [OTA](OTA.md) and [Releasing](RELEASING.md).
- Browser previews cannot demonstrate device permission prompts, widgets, signing, background delivery or native file providers. See the [walkthrough](USER_STORY.md) for the app flow.
