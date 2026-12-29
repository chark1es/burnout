use super::*;

fn toggle(
    app: App,
    label: &'static str,
    read: fn(&Settings) -> bool,
    write: fn(&mut Settings, bool),
) -> impl IntoView {
    let enabled = move || app.state.with(|s| read(&s.settings));
    view! {
     <button class="row" role="switch" aria-checked=move||enabled().to_string()
      on:click=move |_|app.preferences(|s|write(s,!read(s)))>
      {label}<b class="switch-state">{move||if enabled(){"On"}else{"Off"}}</b>
     </button>
    }
}
#[component]
pub(super) fn SettingsScreen(app: App) -> impl IntoView {
    let adjust = move |by: i32| {
        app.preferences(|s| {
            s.default_rest_secs = s
                .default_rest_secs
                .saturating_add_signed(by)
                .clamp(15, MAX_REST)
        })
    };
    let adjust_week = move |v| app.preferences(|s| s.week_start = v);
    // Paint the common controls immediately. Insert the rest as one section
    // once all local queries finish, so an existing row never shifts under a tap.
    let restore = RwSignal::new(None);
    let health = RwSignal::new(None);
    spawn_local(async move {
        let available = call("load_restore_point", json!({}))
            .await
            .map(|value| value.is_string());
        restore.try_set(Some(available));
    });
    spawn_local(async move {
        let access = health_access(false).await;
        health.try_set(Some(access));
    });
    view! {
    <Header app title="Settings"/>
    <h1>"Settings"</h1>
    <h2>"Weight unit"</h2><Units app/>
    <h2 class="rule">"Rest timer"</h2>
    <p class="small">"This is the starting time for each exercise. Change it during a workout to remember a different time for that exercise."</p>
    <div class="rest"><span>"Default"</span>
    <button aria-label="Subtract 15 seconds" on:click=move |_|adjust(-15)>"−15"</button>
    <strong>{move||app.state.with(|s|duration(s.settings.default_rest_secs))}</strong>
    <button aria-label="Add 15 seconds" on:click=move |_|adjust(15)>"+15"</button></div>
    {toggle(app,"Timer sound",|s|s.sound,|s,v|s.sound=v)}
    {toggle(app,"Haptic feedback",|s|s.haptics,|s,v|s.haptics=v)}
    <h2 class="rule">"Calendar"</h2>
    <today::RestDays app/>
    <h3>"Start the week on"</h3>
    <div class="choices">{[WeekStart::Monday,WeekStart::Sunday].map(|v|view!{
    <button aria-pressed=move||app.state.with(|s|(s.settings.week_start==v).to_string()) on:click=move |_|adjust_week(v)>{if v==WeekStart::Monday{"Monday"}else{"Sunday"}}</button>
    })}</div>
    {move||match (health.get(),restore.get(),app.info.get()){
        (Some(access),Some(restore),info) if !info.is_null()=>
            view!{<SettingsDetails app access restore info/>}.into_any(),
        _=>view!{<p role="status">"Loading settings…"</p>}.into_any()
    }}
    }
}

#[component]
fn SettingsDetails(
    app: App,
    access: Result<String, String>,
    restore: Result<bool, String>,
    info: Value,
) -> impl IntoView {
    let active = app.state.with_untracked(|s| s.active.is_some());
    // Snapshot previous results; a new check reports through Notices without
    // adding a variable-height paragraph in the middle of an open screen.
    let previous = app.update.get_untracked();
    let checking = move || app.checking.get() == Some(Check::Manual);
    let service = match info["platform"].as_str() {
        Some("ios") => "Apple Health",
        Some("android") => "Health Connect",
        _ => "Health",
    };
    view! {
    <Health app access service/>
    <h2 class="rule">"Your data"</h2>
    <p class="small">"Back up your workouts, settings, exercises and animations. Keep the file private. Anyone with it can read your data."</p>
    {active.then(||view!{<p>"Finish your workout before importing or exporting."</p>})}
    <button class="row action" disabled=active on:click=move |_|share(app)>"Export backup"<Arrow/></button>
    <button class="row action" disabled=active on:click=move |_|pick(app)>"Import backup"<Arrow/></button>
    {match restore {
        Ok(true)=>view!{<button class="row action" disabled=active on:click=move |_|app.push(Route::Restore)>"Restore before import"<Arrow/></button>}.into_any(),
        Ok(false)=>().into_any(),
        Err(message)=>view!{<p role="alert">{message}</p>}.into_any()
    }}
    <h2 class="rule">"Updates"</h2>
    {match info["ota_configured"].as_bool(){
      Some(true)=>view!{
        {toggle(app,"Check automatically",|s|s.auto_update,|s,v|s.auto_update=v)}
        <button class="row action" disabled=checking aria-busy=move||checking().to_string()
            on:click=move |_|app.start_updates(Check::Manual)>
            "Check for updates"<Arrow/>
        </button>
        {(!previous.is_empty()).then(||view!{<p>{previous}</p>})}
      }.into_any(),
      Some(false)=>view!{<p>"In-app updates aren’t enabled on this build."</p>}.into_any(),
      None=>view!{<p>{backend::user_message("app_info")}</p>}.into_any()
    }}
    <p class="small">"Screen and content updates can arrive in the app. Changes to health access, widgets or native features need an app store update."</p>
    <h2 class="rule">"About & privacy"</h2>
    <p>"Burnout saves workouts on this device. No account, ads or tracking. Health readings stay out of your workout file and backups."</p>
    <p class="small">{format!("Burnout {} · Interface {}",info["app_version"].as_str().unwrap_or(env!("CARGO_PKG_VERSION")),info["ui_version"].as_str().unwrap_or(env!("CARGO_PKG_VERSION")))}</p>
    <details><summary>"Font licences"</summary><pre>{include_str!("../fonts/anybody-OFL.txt")}</pre><pre>{include_str!("../fonts/instrument-sans-OFL.txt")}</pre></details>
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
fn Health(app: App, access: Result<String, String>, service: &'static str) -> impl IntoView {
    let status = RwSignal::new(access.unwrap_or_else(|_| "error".into()));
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
                Err(message) => app.error(message),
            }
        })
    };
    let settings = move |_| {
        spawn_local(async move {
            if let Err(message) = plugin("health_open_settings", json!({})).await {
                app.error(message)
            }
        })
    };
    view! {
    <h2 class="rule">{service}</h2>
    <p>"See heart rate, resting heart rate, active calories and workout time alongside your sets. Burnout only reads these numbers to show them in day details. It never saves them or writes to your health app."</p>
    <p class="small">"Sharing is optional. You can log every workout without it."</p>
    <p role="status">{move||match status.get().as_str(){
     "error"=>backend::user_message("plugin:burnout|health_status"),
     "not_asked"=>"You haven’t been asked for access yet.",
     "asked"=>"Access requested. Apple Health keeps your choices private. Only shared readings will appear.",
     "granted"=>"Your device allows access.",
     "partial"=>"Only some readings are available. You choose which to share.",
     "denied"=>"Access is off. You can allow it in your device settings.",
     "needs_install"=>"Install or update Health Connect to see your readings.",
     _=>"Health readings aren’t available on this device."
    }}</p>
    {move||{
     let value=status.get();
     let on=app.state.with(|s|s.settings.health_enabled);
     let allowed=matches!(value.as_str(),"asked"|"granted"|"partial");
     let request=value=="not_asked";
     let manage=allowed||matches!(value.as_str(),"denied"|"needs_install");
     view!{
      {request.then(||view!{<button class="row action" on:click=move |_|check(true)>"Choose what to share"<Arrow/></button>})}
      {allowed.then(||toggle(app,"Show health readings",|s|s.health_enabled,|s,v|s.health_enabled=v))}
      {(on&&allowed).then(||view!{<p class="small">"Tap a workout day to see available readings."</p>})}
      {manage.then(||view!{<button class="row action" on:click=settings>{if value=="needs_install"{"Get Health Connect"}else{"Manage access"}}<Arrow/></button>})}
      {(manage||value=="error").then(||view!{<button class="action" on:click=move |_|check(false)>"Refresh access"</button>})}
     }
    }}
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
    let p = app.preview.read_untracked();
    let p = p.as_ref().unwrap();
    view! {
    <Header app title="Import"/>
    <h1>"Check your backup"</h1>
    <p>{format!("Burnout {} · {}",p.app_version,local_day(p.exported_at_ms,offset()).unwrap_or_default())}</p>
    {[("Workouts",p.workouts),("Sets",p.sets),("Exercises",p.exercises),("Animations",p.animations)].map(|(label,n)|view!{<div class="row">{label}<strong>{n}</strong></div>})}
    <h2>"Merge"</h2><p>"Add missing entries. Keep your settings and your copy of any entry that already exists."</p>
    <button class="slab" on:click=move |_|apply(ImportMode::Merge)>"Merge backup"<Arrow/></button>
    <h2>"Replace"</h2><p>"Use only the data and settings in this backup. You can restore your previous data from Settings."</p>
    {move||if replace.get(){view!{
    <button class="slab danger" on:click=move |_|apply(ImportMode::Replace)>"Confirm replacement"</button>
    <button on:click=move |_|replace.set(false)>"Cancel"</button>
    }.into_any()}else{view!{<button class="row danger" on:click=move |_|replace.set(true)>"Replace all data"<Arrow/></button>}.into_any()}}
    }
}
#[component]
pub(super) fn Restore(app: App) -> impl IntoView {
    let restore = move |_| {
        spawn_local(async move {
            let result = call("load_restore_point", json!({})).await.and_then(|v| {
                backend::decode(
                    "load_restore_point",
                    v.as_str().ok_or(
                        "No previous workouts are available. Choose a backup to import instead.",
                    )?,
                )
            });
            match result {
                Ok(s) => install(app, s, false),
                Err(message) => app.error(message),
            }
        })
    };
    view! {<Header app title="Restore"/><h1>"Undo import?"</h1>
    <p>"Go back to the workouts and settings saved just before your last import. This also removes any changes you made since then."</p>
    <button class="slab danger" on:click=restore>"Restore previous data"</button>
    <button on:click=move |_|app.back()>"Cancel"</button>}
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
