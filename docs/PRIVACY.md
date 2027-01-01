# Burnout privacy policy

Effective January 1, 2027

- **Operator** — chark1es, also doing business as spwnd
- **Privacy and deletion requests** — support@spwnd.dev
- **Account service and database location** — United States, on servers run by a third-party hosting company

Burnout helps you record workouts and food. You can use both diaries without an account. We have no ads or analytics. We do not sell your information or track you across apps.

## Without an account

Your log, notes, moves, figures, settings and unfinished workout stay on your device. Burnout keeps local recovery copies. The browser version uses its own storage. Rest reminders run locally. Widgets use a small summary of workout days and your streak. Anyone who can see your screen may see a reminder or widget.

On your phone, Burnout contacts the account service when you ask for a sign-in code. The browser version checks for an existing session when it opens. These requests send no diary content. Network services receive your IP address when you connect.

Some editions can check for signed interface updates. The update host receives the requested file path and network information such as your IP address. Requests contain no log, health readings or account ID. Under **You → Updates and about**, you can switch off **Update screens automatically** where available.

## If you create an account or sign in

When you ask to sign in or confirm account deletion, we send an 8-digit code to your email address. **Resend** receives your address and the message to deliver the email. We store your email and a hash of the code. Codes work once and expire after 10 minutes. Routine cleanup removes expired codes. For sign-in, Burnout saves the address and a request ID on your device so you can come back to the sign-in screen after reading your email.

Your first successful sign-in creates your account. If you lose access to your mailbox, you lose access to your account once your session ends. The data on your phone stays there. You can export a copy before signing out or clearing the app.

After you sign in we ask for your first and last name. We store what you enter with your account and show it back to you in the app. You can skip this, and change your name later under **You → your account → Name**. We do not send your name to the email or AI services.

For your account we also store an account ID, creation date, session records and hashes of session tokens. The app keeps your sign-in token in protected device storage. The browser uses a secure session cookie. Sessions expire after 30 days of inactivity or 180 days in total, whichever comes first.

Signing in starts sync. This can include entries you made before signing in. The service stores finished workouts, sets, notes, food entries, nutrient values, custom moves, figures and shared settings such as goals. If you enter them, those settings include your height, birth year, sex, activity level and weight history. Burnout uses these only to suggest daily targets and draw your weight. It keeps record IDs and revisions so changes can reach your other devices. An unfinished workout stays on the device. The service uses encrypted connections. Its database contains readable records.

## Meal estimates

Manual entry works without sending anything to an AI provider. If you have access, Burnout asks for your permission before the first estimate. You can withdraw it under **You**. With permission, estimate mode sends your meal text, extra details and language to our service when you send a meal, with a photo if you added one. Nothing is sent while you type. A follow-up answer can resend the meal, photo and rough location. The app re-encodes the photo before upload. Our service creates a fresh JPEG without the original file metadata. Words and faces visible in a picture can still identify you.

**Location is off until you turn it on.** Burnout explains it first, then your phone or browser asks. While it is on, a meal you log for the current day is sent with your location rounded to a hundredth of a degree, about a kilometre. The rounding happens on your device, so our service never receives the exact position. It helps the model recognize local dishes and restaurants. Burnout reads it once when you turn this on and then only for an estimate, never in the background. Neither the app nor our service stores it, and it is not part of the diary. Turn it off beside the meal box, under **You** or in your device settings.

We send those inputs to **OpenRouter and the AI model provider it routes the request to** to estimate nutrients or ask for clarification. We request zero-retention routing and disallow data collection for training. We send no account identifier, email field, saved history or readings from your health app to the model services. For branded or unfamiliar foods the model can also send a search query through OpenRouter to **Parallel**. We ask the model to use only public food and serving information. For a local restaurant the search can name the city or country, never coordinates. Parallel’s own retention policy applies to searches. Keep identifying details out of the text and picture. Processing may take place outside our hosting region.

Our service keeps no photo, location or separate copy of the estimate request text. A successful estimate automatically adds or updates a diary entry. The model shortens your wording into a name and the entry keeps what you typed. Its name and details can include words you typed, your answers and the model’s assumptions. That entry syncs like a manual entry. You can edit or delete it. The photo is never part of the diary.

We store your access to estimates and count successful requests, including clarification questions, to enforce a daily limit. The service keeps a random request ID and day for each use. Routine cleanup removes usage records older than the previous UTC day.

The operator manages access with a private tool in **Discord**. When the operator looks up an account or changes its access, Discord receives the name, email address, account ID, access, daily limit and number of estimates used that day for the accounts shown. It never receives your diary, meals or photos.

## Apple Health and Health Connect

With your permission, Burnout reads heart rate, resting heart rate, active calories, steps and workout sessions to show alongside a workout and under **Activity**. These readings never leave your device through Burnout. We never save, sync or export them, send them for estimates or write to either health service. This is separate from the workout and food information you enter yourself.

You can switch this feature off in Burnout or revoke access in Apple Health or Health Connect. Deleting a Burnout account does not affect the original health records.

## Service logs and security

The account service logs a random request ID, the type of request, response status and elapsed time to troubleshoot failures. The logs contain no request or response content, email addresses, codes, photos or diary entries. To limit abuse, the service keeps temporary counters keyed by hashes of values such as an IP address, email or account ID. IP counters expire independently of account deletion.

The Burnout website sets no cookies, has no analytics and loads nothing from other companies. Its server receives your IP address to answer you.

## Export, sign out and delete

- **Export a copy.** Finish any active workout. If you use sync, open **You**, tap your name or email and choose **Sync now**. Then choose **You → Export and import → Export**. The readable JSON file contains the log on this device, moves, figures and settings. Anyone with the file can read it. You choose the destination. Its provider handles that copy. Import reads only the file you choose.
- **Remove the local account copy.** Go to **You → your account → Sign out**. Check that sync finished first. Signing out clears the local log and can discard unsent changes. Your account remains on the service.
- **Revoke every session.** Choose **You → your account → Sign out on all devices** while online. This ends access to the service across devices. It leaves local copies in place, including on this phone.
- **Delete your account.** While signed in and online, choose **You → your account → Delete account**. Tap **Email me a code**, enter the code from the deletion email and tap **Delete my account**. This permanently removes the account and associated records from the live service and clears the log and recovery copies on this device. If you cannot access the app, contact us at the address above. Never share a code with anyone, including us.
- **Clear other copies.** To remove a guest log or data on another device, clear app data or delete the app and its data. Offloading on iOS can leave files behind. Clear site data in a browser. Remove exported files and device backups separately. We cannot remotely erase these copies.

We keep synced records until you remove them or delete the account. After a synced deletion we keep a marker with the record ID and revision so other devices can apply the deletion. It has no diary content and goes away with the account. Earlier database backups may contain deleted records for up to **30 days**. We reapply deletions before restoring a backup to service.

Your operating system may include your log in its own backup or device transfer. Your device settings and backup provider control those copies. They can outlast a deletion from Burnout.

For questions or requests about your information, contact the operator above. We will publish changes here with a new effective date.
