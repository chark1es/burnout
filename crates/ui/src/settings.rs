use super::*;

fn stepper(app: App) -> impl IntoView {
    let adjust = move |by: i32| {
        app.preferences(|s| {
            s.default_rest_secs = s
                .default_rest_secs
                .saturating_add_signed(by)
                .clamp(15, MAX_REST)
        })
    };
    view! {
        <div class="rest">
            <span>"Rest between sets "<b class="tnum">{move || app.state.with(|s| duration(s.settings.default_rest_secs))}</b></span>
            <button aria-label="Subtract 15 seconds" on:click=move |_| adjust(-15)>"−15"</button>
            <button aria-label="Add 15 seconds" on:click=move |_| adjust(15)>"+15"</button>
        </div>
    }
}

#[component]
pub(super) fn You(app: App) -> impl IntoView {
    let head = move || {
        app.session.with(|s| match s {
            Session::SignedIn(me) => {
                let name = account::called(&me.user);
                let email = (name != me.user.email).then(|| me.user.email.clone());
                Some((name, email, true))
            }
            Session::Offline => Some(("Signed in".into(), None, true)),
            Session::Guest => Some((String::new(), None, false)),
            _ => None,
        })
    };
    let kcal = move || {
        app.state
            .with(|s| s.settings.kcal_target)
            .map_or_else(|| "None".into(), |t| format!("{} kcal", thousands(t)))
    };
    view! {
        <h1 class="title">"You"</h1>
        {move || head().map(|(name, email, inside)| if inside {
            view! { <div class="rows"><button class="row" on:click=move |_| app.push(Route::Account)>
                <span>{name}{email.map(|e| view! { <small>{e}</small> })}<small role="status">{move || app.sync.status.with(account::sync_text)}</small></span>{icon("next")}</button></div> }.into_any()
        } else {
            view! { <button class="btn" on:click=move |_| app.push(Route::SignIn)>"Sign in or create an account"</button>
                <p class="quiet gap-2">"Keeps your data safe and the same on every device."</p> }.into_any()
        })}
        <h2 class="label">"Units"</h2>
        <div class="rows">
            <div class="row"><span>"Weight"</span>{segments("Weight unit", vec![(Unit::Kg, "kg".into()), (Unit::Lb, "lb".into())],
                move || app.state.with(|s| s.settings.unit),
                // Height stays as it was, even if it only followed until now.
                move |u| app.preferences(|s| { s.height_unit = Some(s.height_unit()); s.unit = u }))}</div>
            <div class="row"><span>"Height"</span>{segments("Height unit", vec![(HeightUnit::Cm, "cm".into()), (HeightUnit::Ft, "ft".into())],
                move || app.state.with(|s| s.settings.height_unit()), move |u| app.preferences(|s| s.height_unit = Some(u)))}</div>
        </div>
        <p class="quiet gap-2">"Used everywhere in Burnout. Changing them never changes what you logged."</p>
        <h2 class="label">"Training"</h2>
        <div class="rows">
            <div class="row">{stepper(app)}</div>
            {link_row(app, "Rest days in a streak", move || app.state.with(|s| s.settings.streak_rest_days), Route::Streak)}
            {switch(app, "Sound when rest ends", |s| s.sound, |s, v| s.sound = v)}
            {switch(app, "Vibration", |s| s.haptics, |s, v| s.haptics = v)}
            <div class="row"><span>"Week starts"</span>{segments("Week starts", vec![(WeekStart::Monday, "Mon".into()), (WeekStart::Sunday, "Sun".into())],
                move || app.state.with(|s| s.settings.week_start), move |d| app.preferences(|s| s.week_start = d))}</div>
        </div>
        <h2 class="label">"Food"</h2>
        <div class="rows"><button class="row" on:click=move |_| app.push(Route::Targets(app.date.get_untracked()))>
            <span>"Daily targets"</span><span class="end">{kcal}</span>{icon("next")}</button>
            {link_row(app, "Body and goal", "", Route::Plan { welcome: false })}
            {move || app.session.with(Session::may_estimate).then(|| view! {
                <button class="row" role="switch" aria-checked=move || app.state.with(|s| s.settings.journal_consent).to_string()
                    on:click=move |_| {
                        if app.state.with_untracked(|s| s.settings.journal_consent) {
                            app.preferences(|s| s.journal_consent = false);
                        } else {
                            app.push(Route::Consent(None));
                        }
                    }>
                    <span>"Meal estimates and web search"</span><i class="toggle" aria-hidden="true"></i>
                </button>
                <button class="row" role="switch" aria-checked=move || app.state.with(|s| s.settings.share_location).to_string()
                    on:click=move |_| food::toggle_location(app)>
                    <span>"Rough location with estimates"</span><i class="toggle" aria-hidden="true"></i>
                </button>
            })}</div>
        <h2 class="label">"App"</h2>
        <div class="rows" style="margin-bottom:20px">
            <div class="row"><span>"Theme"</span>{segments("Theme", vec![(Theme::System, "Auto".into()), (Theme::Light, "Light".into()), (Theme::Dark, "Dark".into())],
                move || app.state.with(|s| s.settings.theme), move |t| app.preferences(|s| s.theme = t))}</div>
            {link_row(app, "Health data", "", Route::Health)}
            {link_row(app, "Export and import", "", Route::Data)}
            {link_row(app, "Updates and about", "", Route::About)}
        </div>
    }
}

#[component]
pub(super) fn Data(app: App) -> impl IntoView {
    let active = move || app.state.with(|s| s.active.is_some());
    let restore = RwSignal::new(false);
    spawn_local(async move {
        if let Ok(v) = call("load_restore_point", json!({})).await {
            restore.try_set(v.is_string());
        }
    });
    view! {
        <Screen app title="Export and import">
            <p class="gap-3">"One file with your workouts, food diary, settings, moves and figures. Anyone who has it can read it, so keep it private."</p>
            {move || active().then(|| view! { <p class="quiet gap-3">"Finish your workout first."</p> })}
            <div class="rows gap-4">
                <button class="row" disabled=active on:click=move |_| share(app)><span>"Export"</span>{icon("next")}</button>
                <button class="row" disabled=active on:click=move |_| pick(app)><span>"Import a file"</span>{icon("next")}</button>
                <Show when=move || restore.get()>
                    <button class="row" disabled=active on:click=move |_| app.push(Route::Restore)><span>"Undo the last import"</span>{icon("next")}</button>
                </Show>
            </div>
        </Screen>
    }
}

/// The published policy, word for word, so the app and the website agree.
#[component]
pub(super) fn Privacy(app: App) -> impl IntoView {
    let blocks = policy(include_str!("../../../docs/PRIVACY.md"));
    view! {
        <Screen app title="Privacy policy">
            <div class="prose">{blocks.into_iter().map(|(kind, text)| match kind {
                Block::Heading => view! { <h2>{text}</h2> }.into_any(),
                Block::Item => view! { <p class="item">{text}</p> }.into_any(),
                Block::Text => view! { <p>{text}</p> }.into_any(),
            }).collect_view()}</div>
        </Screen>
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
enum Block {
    Heading,
    Item,
    Text,
}
/// The few Markdown forms the policy uses. The title is the screen's title.
fn policy(source: &str) -> Vec<(Block, String)> {
    source
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("# "))
        .map(|line| {
            let (kind, text) = if let Some(text) = line.strip_prefix("## ") {
                (Block::Heading, text)
            } else if let Some(text) = line.strip_prefix("- ") {
                (Block::Item, text)
            } else {
                (Block::Text, line)
            };
            (kind, text.replace("**", ""))
        })
        .collect()
}

#[component]
pub(super) fn About(app: App) -> impl IntoView {
    app.load_info();
    let info = move || app.info.get();
    let checking = move || app.checking.get() == Some(Check::Manual);
    view! {
            <Screen app title="Updates and about">
                <div class="rows gap-3">
                    {move || (info()["ota_configured"] == true).then(|| view! {
                        {switch(app, "Update screens automatically", |s| s.auto_update, |s, v| s.auto_update = v)}
                        <button class="row" disabled=checking aria-busy=move || checking().to_string() on:click=move |_| app.start_updates(Check::Manual)>
                            <span>{move || if app.update_ready() { "View update" } else { "Check for updates" }}</span>
                            <span class="end quiet" role="status">{move || checking().then_some("Checking…")}</span>
                        </button>
                    })}
                    <div class="row"><span>"Version"</span><span class="end tnum">{move || format!("Burnout {} · Interface {}",
                        info()["app_version"].as_str().unwrap_or(env!("CARGO_PKG_VERSION")), info()["ui_version"].as_str().unwrap_or(env!("CARGO_PKG_VERSION")))}</span></div>
                </div>
                {move || {
                    let message = app.update.get();
                    (!message.is_empty()).then(|| view! { <p class="gap-3">{message}</p> })
                }}
                <div class="group"><h2>"Privacy"</h2>
                <p>"Without an account, your data stays on this phone. With one, workouts, meals, moves and settings are also stored on the Burnout service. Health readings never leave the phone. No ads, no tracking."</p>
                <div class="rows gap-3">{link_row(app, "Privacy policy", "", Route::Privacy)}</div>
            </div>
            <details class="gap-4"><summary>"Licences"</summary>
                    <pre>{include_str!("../fonts/host-grotesk-OFL.txt")}</pre>
    </details>
            </Screen>
        }
}

async fn health_access(request: bool) -> Result<String, String> {
    let command = if request {
        "health_request"
    } else {
        "health_status"
    };
    let response = plugin(command, json!({})).await?;
    response["status"]
        .as_str()
        .map(String::from)
        .ok_or_else(|| {
            backend::failure(
                &format!("plugin:burnout|{command}"),
                "missing health status",
            )
        })
}

#[component]
pub(super) fn HealthScreen(app: App) -> impl IntoView {
    let service = move || match app
        .info
        .with(|i| i["platform"].as_str().map(str::to_owned))
        .as_deref()
    {
        Some("ios") => "Apple Health",
        Some("android") => "Health Connect",
        _ => "Health data",
    };
    let status = RwSignal::new(String::new());
    let check = move |request: bool| {
        spawn_local(async move {
            match health_access(request).await {
                Ok(value) => {
                    if request {
                        let enabled = matches!(value.as_str(), "asked" | "granted" | "partial");
                        app.preferences(|s| s.health_enabled = enabled);
                    }
                    status.try_set(value);
                }
                Err(message) => {
                    if status.with_untracked(String::is_empty) {
                        status.try_set("error".into());
                    }
                    app.error(message)
                }
            }
        })
    };
    check(false);
    let manage = move |_| {
        spawn_local(async move {
            if let Err(message) = plugin("health_open_settings", json!({})).await {
                app.error(message)
            }
        })
    };
    view! {
        <Screen app>
            <h1 class="gap-2">{service}</h1>
            <p class="gap-3">"See your heart rate, active calories and workout time next to your sets, and your steps under Activity. Burnout only reads these numbers to show them to you. It never stores or sends them, and never writes to your health app."</p>
            <p class="quiet" role="status" style="margin:16px 0">{move || match status.get().as_str() {
                "" => "Checking…",
                "error" => backend::user_message("plugin:burnout|health_status"),
                "not_asked" => "Optional. Everything else works without it.",
                "asked" => "You’ve been asked. Apple Health keeps your choice private, so only shared readings show up.",
                "granted" => "Connected.",
                "partial" => "Connected, with only some readings shared.",
                "denied" => "Access is off. You can turn it on in your phone’s settings.",
                "needs_install" => "Install or update Health Connect to see readings.",
                _ => "This device has no health data to read.",
            }}</p>
            {move || {
                let value = status.get();
                let allowed = matches!(value.as_str(), "asked" | "granted" | "partial");
                // iOS asks again once Burnout reads something new. What was on can still be turned off.
                let on = value == "not_asked" && app.state.with_untracked(|s| s.settings.health_enabled);
                view! {
                    {(value == "not_asked").then(|| view! { <button class="btn" on:click=move |_| check(true)>"Choose what to share"</button> })}
                    <div class="rows">
                        {(allowed || on).then(|| switch(app, "Show in Burnout", |s| s.health_enabled, |s, v| s.health_enabled = v))}
                        {(allowed || matches!(value.as_str(), "denied" | "needs_install")).then(|| view! {
                            <button class="row" on:click=manage><span>{if value == "needs_install" { "Get Health Connect" } else { "Manage access" }}</span>{icon("next")}</button>
                            <button class="row" on:click=move |_| check(false)><span>"Check again"</span></button> })}
                    </div>
                }
            }}
        </Screen>
    }
}
fn share(app: App) {
    let data = app
        .state
        .with_untracked(|s| export(s, now(), env!("CARGO_PKG_VERSION")));
    let data = match data {
        Ok(data) => data,
        Err(e) => {
            leptos::logging::error!("Export failed: {e}");
            return app.error(
                "Couldn’t create your backup. Check that your data fits in 20 MB and try again.",
            );
        }
    };
    spawn_local(async move {
        match plugin(
            "share_file",
            json!({"filename":format!("burnout-{}.json",backend::today()),"contents":data}),
        )
        .await
        {
            Err(message) => app.error(message),
            // A cancelled iOS share sheet and an unavailable Android share
            // target both return false. Avoid claiming the backup was saved.
            Ok(reply) if reply["shared"] != true => {
                app.error("Backup wasn’t shared. Tap Export backup to try again.")
            }
            Ok(_) => {}
        }
    });
}

fn import_message(detail: &str) -> &str {
    match detail {
        "The backup checksum does not match. Choose an undamaged copy."
        | "Choose a backup no larger than 20 MB."
        | "Choose a Burnout JSON backup."
        | "Finish your workout before importing." => detail,
        "This backup needs a different version of Burnout." | "Unsupported data version." => {
            "This backup needs a different version of Burnout. Update the app or choose another file."
        }
        "Duplicate ID." => "Some entries share the same identifier. Choose another backup.",
        _ => "Couldn’t read all the workout data. Choose an undamaged Burnout backup.",
    }
}

fn import_error(app: App, detail: &str) {
    leptos::logging::warn!("Import failed: {detail}");
    app.error(import_message(detail));
}
fn pick(app: App) {
    spawn_local(async move {
        let result = plugin("pick_file", json!({})).await;
        let v = match result {
            Ok(v) => v,
            Err(message) => return app.error(message),
        };
        let Some(text) = v["contents"].as_str() else {
            return;
        };
        match preview_import(text) {
            Ok(preview) => {
                app.preview.set(Some(preview));
                app.push(Route::Import)
            }
            Err(e) => import_error(app, &e),
        }
    });
}
fn account_copy(app: App) -> RwSignal<bool> {
    let account = RwSignal::new(app.session.with_untracked(Session::signed_in));
    spawn_local(async move {
        if app.sync.owner().await.is_some() {
            account.try_set(true);
        }
    });
    account
}

fn install(app: App, mode: Option<ImportMode>) {
    if app.busy.get_untracked() || app.state.with_untracked(|s| s.active.is_some()) {
        return;
    }
    app.busy.set(true);
    app.sync.forget();
    spawn_local(async move {
        let result: Result<AppState, String> = async {
            let (next, restore) = if let Some(mode) = mode {
                let next = app
                    .preview
                    .with_untracked(|p| {
                        app.state
                            .with_untracked(|s| p.as_ref().unwrap().applied(s, mode))
                    })
                    .map_err(|e| import_message(&e).to_owned())?;
                (next, Some(app.state.with_untracked(backend::encode)?))
            } else {
                let v = call("load_restore_point", json!({})).await?;
                let mut next = backend::decode(
                    "load_restore_point",
                    v.as_str().ok_or("There’s no earlier copy on this phone.")?,
                )?;
                app.state.with_untracked(|s| next.replacing(s));
                (next, None)
            };
            let json = backend::encode(&next)?;
            call("save_state", json!({"json":json, "restore":restore})).await?;
            Ok(next)
        }
        .await;
        app.busy.set(false);
        match result {
            Err(message) => app.error(format!("Your workouts haven’t changed. {message}")),
            Ok(next) => {
                app.state.set(next);
                app.unsaved.set(String::new());
                app.home();
                app.preview.set(None);
                app.success(if mode.is_some() {
                    "Backup imported."
                } else {
                    "Previous workouts restored."
                })
            }
        }
        app.sync.soon(app);
    });
}
#[component]
pub(super) fn ImportScreen(app: App) -> impl IntoView {
    let replace = RwSignal::new(false);
    let account = account_copy(app);
    let apply = move |mode| install(app, Some(mode));
    let (exported, version, counts) = app.preview.with_untracked(|p| {
        let p = p.as_ref().unwrap();
        (
            local_day(p.exported_at_ms, offset())
                .map(|d| short_day(&d))
                .unwrap_or_default(),
            p.app_version.clone(),
            [
                ("Workouts", p.workouts),
                ("Sets", p.sets),
                ("Foods", p.foods),
                ("Moves", p.exercises),
                ("Figures", p.animations),
            ],
        )
    });
    view! {
        <Screen app title="Import">
            <h1 class="gap-2">"What’s in this file"</h1>
            <p class="quiet gap-2">{format!("Exported {exported} from Burnout {version}")}</p>
            <div class="rows gap-4">
                {counts.map(|(label, n)| view! {
                    <div class="row"><span>{label}</span><b class="tnum">{n}</b></div> })}
            </div>
            <div class="stack gap-5">
                <button class="btn" on:click=move |_| apply(ImportMode::Merge)>"Add to what’s here"</button>
                <p class="quiet">"Keeps your settings and your version of anything that’s in both."</p>
                {move || if replace.get() {
                    view! { <p class="gap-3">{move || if account.get() {
                        "This replaces what’s on this phone. Anything else in your account stays there and comes back when it syncs."
                    } else {
                        "This replaces everything on this phone. You can undo it under Export and import."
                    }}</p>
                        <button class="btn soft" on:click=move |_| apply(ImportMode::Replace)>"Yes, replace everything"</button>
                        <button class="quiet-btn" on:click=move |_| replace.set(false)>"Cancel"</button> }.into_any()
                } else {
                    view! { <button class="quiet-btn" on:click=move |_| replace.set(true)>"Replace everything instead"</button> }.into_any()
                }}
            </div>
        </Screen>
    }
}
#[component]
pub(super) fn Restore(app: App) -> impl IntoView {
    let account = account_copy(app);
    let restore = move |_| install(app, None);
    view! {
        <Screen app title="Undo import">
            <h1 class="gap-2">"Undo the last import?"</h1>
            <p class="gap-3">{move || if account.get() {
                "This restores the copy from before the import. Anything else in your account comes back when it syncs. You’ll lose any new changes that haven’t synced."
            } else {
                "This brings back everything as it was just before the import. Anything you logged since then is removed."
            }}</p>
            <div class="stack gap-5">
                <button class="btn" on:click=restore>"Undo import"</button>
                <button class="btn soft" on:click=move |_| app.back()>"Keep things as they are"</button>
            </div>
        </Screen>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_whole_policy_is_readable_in_the_app() {
        let source = include_str!("../../../docs/PRIVACY.md");
        let blocks = policy(source);
        assert_eq!(
            blocks.iter().filter(|b| b.0 == Block::Heading).count(),
            source.matches("\n## ").count()
        );
        // Anything this small reader cannot show would leave its marks behind.
        for (_, text) in &blocks {
            assert!(
                !text.contains("**") && !text.contains("](") && !text.starts_with(['#', '|', '>']),
                "{text}"
            );
        }
    }

    #[test]
    fn invalid_backup_fields_are_not_echoed() {
        assert_eq!(
            import_message("Invalid workout data: unknown variant 'untrusted value'"),
            "Couldn’t read all the workout data. Choose an undamaged Burnout backup."
        );
        let checksum = "The backup checksum does not match. Choose an undamaged copy.";
        assert_eq!(import_message(checksum), checksum);
    }
}
