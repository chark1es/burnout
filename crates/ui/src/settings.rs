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
            <span>"Rest between sets "<b class="num" style="font-size:1.0625rem">{move || app.state.with(|s| duration(s.settings.default_rest_secs))}</b></span>
            <button aria-label="Subtract 15 seconds" on:click=move |_| adjust(-15)>"−15"</button>
            <button aria-label="Add 15 seconds" on:click=move |_| adjust(15)>"+15"</button>
        </div>
    }
}

#[component]
pub(super) fn You(app: App) -> impl IntoView {
    let head = move || {
        app.session.with(|s| match s {
            Session::SignedIn(me) => Some((me.user.email.clone(), true)),
            Session::Offline => Some(("Signed in".into(), true)),
            Session::Guest => Some(("Not signed in".into(), false)),
            _ => None,
        })
    };
    view! {
        <h1 class="top">"You"</h1>
        <div style="margin-top:18px">{move || head().map(|(name, inside)| if inside {
            view! { <div class="rows"><button class="row" on:click=move |_| app.push(Route::Account)>
                <span>{name}<small role="status">{move || app.sync.status.with(account::sync_text)}</small></span>{icon("next")}</button></div> }.into_any()
        } else {
            view! { <p class="quiet" style="margin-bottom:14px">"Sign in to keep your workouts and food diary safe and in step across devices."</p>
                <div class="stack" style="grid-template-columns:1fr 1fr">
                    <button class="btn" on:click=move |_| app.push(Route::SignIn { create: true })>"Create account"</button>
                    <button class="btn soft" on:click=move |_| app.push(Route::SignIn { create: false })>"Sign in"</button></div> }.into_any()
        })}</div>
        <div class="group"><h2>"Training"</h2>
            <div class="stack" style="gap:14px">
                {account::units(app)}
                <div class="rows">
                    <div class="row">{stepper(app).into_any()}</div>
                    {switch(app, "Sound when rest ends", |s| s.sound, |s, v| s.sound = v)}
                    {switch(app, "Vibration", |s| s.haptics, |s, v| s.haptics = v)}
                    {link_row(app, "Streak and rest days", move || app.state.with(|s| match s.settings.streak_rest_days { 0 => "Every day".into(), n => quantity(n as usize, "rest day") }), Route::Streak)}
                </div>
            </div>
        </div>
        <div class="group"><h2>"Food"</h2><div class="rows">
            {link_row(app, "Daily targets", move || app.state.with(|s| s.settings.kcal_target.map(|t| format!("{} kcal", thousands(t))).unwrap_or_else(|| "None".into())), Route::Targets)}
        </div></div>
        <div class="group"><h2>"Look"</h2>
            <div class="stack" style="gap:14px">
                {segments("Theme", vec![(Theme::System, "Automatic".into()), (Theme::Light, "Light".into()), (Theme::Dark, "Dark".into())],
                    move || app.state.with(|s| s.settings.theme), move |t| app.preferences(|s| s.theme = t))}
                {segments("First day of the week", vec![(WeekStart::Monday, "Week from Monday".into()), (WeekStart::Sunday, "From Sunday".into())],
                    move || app.state.with(|s| s.settings.week_start), move |d| app.preferences(|s| s.week_start = d))}
            </div>
        </div>
        <div class="group rows" style="margin-bottom:28px">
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
            <p style="margin-top:12px">"One file with your workouts, food diary, settings, moves and figures. Anyone who has it can read it, so keep it private."</p>
            {move || active().then(|| view! { <p class="quiet" style="margin-top:12px">"Finish your workout first."</p> })}
            <div class="rows" style="margin-top:20px">
                <button class="row" disabled=active on:click=move |_| share(app)><span>"Export"</span>{icon("next")}</button>
                <button class="row" disabled=active on:click=move |_| pick(app)><span>"Import a file"</span>{icon("next")}</button>
                <Show when=move || restore.get()>
                    <button class="row" disabled=active on:click=move |_| app.push(Route::Restore)><span>"Undo the last import"</span>{icon("next")}</button>
                </Show>
            </div>
        </Screen>
    }
}

#[component]
pub(super) fn About(app: App) -> impl IntoView {
    let info = move || app.info.get();
    let checking = move || app.checking.get() == Some(Check::Manual);
    let previous = app.update.get_untracked();
    view! {
            <Screen app title="Updates and about">
                <div class="rows" style="margin-top:12px">
                    {move || (info()["ota_configured"] == true).then(|| view! {
                        {switch(app, "Update screens automatically", |s| s.auto_update, |s, v| s.auto_update = v)}
                        <button class="row" disabled=checking aria-busy=move || checking().to_string() on:click=move |_| app.start_updates(Check::Manual)>
                            <span>"Check for updates"</span></button>
                    })}
                    <div class="row"><span>"Version"</span><span class="end tnum">{move || format!("Burnout {} · Interface {}",
                        info()["app_version"].as_str().unwrap_or(env!("CARGO_PKG_VERSION")), info()["ui_version"].as_str().unwrap_or(env!("CARGO_PKG_VERSION")))}</span></div>
                </div>
                {(!previous.is_empty()).then(|| view! { <p style="margin-top:14px">{previous}</p> })}
                <div class="group"><h2>"Privacy"</h2>
                    <p>"Without an account, everything stays on this phone. With one, your workouts, food diary, moves and settings are also stored on the Burnout service so your devices stay in step. There are no ads and no tracking."</p>
                    <p class="quiet" style="margin-top:10px">"Readings from Apple Health or Health Connect never leave the phone. Meal text and photos are sent only when you ask for an estimate, and photos aren’t kept."</p>
                </div>
                <details style="margin-top:20px"><summary>"Licences"</summary>
                    <pre>{include_str!("../fonts/gabarito-OFL.txt")}</pre><pre>{include_str!("../fonts/hanken-grotesk-OFL.txt")}</pre>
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
            <h1 style="margin-top:14px">{service}</h1>
            <p style="margin-top:12px">"See your heart rate, active calories and workout time next to your sets. Burnout only reads these numbers to show them on a workout day. It never stores or sends them, and never writes to your health app."</p>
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
                view! {
                    {(value == "not_asked").then(|| view! { <button class="btn" on:click=move |_| check(true)>"Choose what to share"</button> })}
                    <div class="rows">
                        {allowed.then(|| switch(app, "Show on workout days", |s| s.health_enabled, |s, v| s.health_enabled = v))}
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
fn install(app: App, next: AppState, save_point: bool) {
    if app.busy.get_untracked() {
        return;
    }
    app.busy.set(true);
    spawn_local(async move {
        let result: Result<(), String> = async {
            if save_point {
                let prev = app.state.with_untracked(backend::encode)?;
                call("save_restore_point", json!({"json":prev})).await?;
            }
            let json = backend::encode(&next)?;
            call("save_state", json!({"json":json})).await?;
            Ok(())
        }
        .await;
        app.busy.set(false);
        match result {
            Err(message) => app.error(format!("Your workouts haven’t changed. {message}")),
            Ok(()) => {
                app.state.set(next);
                app.unsaved.set(String::new());
                app.home();
                app.preview.set(None);
                app.success(if save_point {
                    "Backup imported."
                } else {
                    "Previous workouts restored."
                })
            }
        }
    });
}
#[component]
pub(super) fn ImportScreen(app: App) -> impl IntoView {
    let replace = RwSignal::new(false);
    let apply = move |mode| {
        let next = app.preview.with_untracked(|p| {
            app.state
                .with_untracked(|s| p.as_ref().unwrap().applied(s, mode))
        });
        match next {
            Ok(s) => install(app, s, true),
            Err(e) => import_error(app, &e),
        }
    };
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
            <h1 style="margin-top:14px">"What’s in this file"</h1>
            <p class="quiet" style="margin-top:8px">{format!("Exported {exported} from Burnout {version}")}</p>
            <div class="rows" style="margin-top:18px">
                {counts.map(|(label, n)| view! {
                    <div class="row"><span>{label}</span><b class="tnum">{n}</b></div> })}
            </div>
            <div class="stack" style="margin-top:26px">
                <button class="btn" on:click=move |_| apply(ImportMode::Merge)>"Add to what’s here"</button>
                <p class="quiet">"Keeps your settings and your version of anything that’s in both."</p>
                {move || if replace.get() {
                    view! { <p style="margin-top:14px">"This replaces everything on this phone. You can undo it under Export and import."</p>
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
    let restore = move |_| {
        spawn_local(async move {
            let result = call("load_restore_point", json!({})).await.and_then(|v| {
                backend::decode(
                    "load_restore_point",
                    v.as_str().ok_or("There’s no earlier copy on this phone.")?,
                )
            });
            match result {
                Ok(s) => install(app, s, false),
                Err(message) => app.error(message),
            }
        })
    };
    view! {
        <Screen app title="Undo import">
            <h1 style="margin-top:14px">"Undo the last import?"</h1>
            <p style="margin-top:12px">"This brings back everything as it was just before the import. Anything you logged since then is removed."</p>
            <div class="stack" style="margin-top:24px">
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
    fn invalid_backup_fields_are_not_echoed() {
        assert_eq!(
            import_message("Invalid workout data: unknown variant 'untrusted value'"),
            "Couldn’t read all the workout data. Choose an undamaged Burnout backup."
        );
        let checksum = "The backup checksum does not match. Choose an undamaged copy.";
        assert_eq!(import_message(checksum), checksum);
    }
}
