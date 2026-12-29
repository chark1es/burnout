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
    let restore = RwSignal::new(false);
    spawn_local(async move {
        if let Ok(value) = call("load_restore_point", json!({})).await {
            restore.try_set(value.is_string());
        }
    });
    let active = app.state.with_untracked(|s| s.active.is_some());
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
    <Health app/>
    <h2 class="rule">"Your data"</h2>
    <p class="small">"Back up your workouts, settings, exercises and animations. Keep the file private. Anyone with it can read your data."</p>
    {active.then(||view!{<p>"Finish your workout before importing or exporting."</p>})}
    <button class="row action" disabled=active on:click=move |_|share(app)>"Export backup"<Arrow/></button>
    <button class="row action" disabled=active on:click=move |_|pick(app)>"Import backup"<Arrow/></button>
    {move||restore.get().then(||view!{<button class="row action" disabled=active on:click=move |_|app.push(Route::Restore)>"Restore before import"<Arrow/></button>})}
    <h2 class="rule">"Updates"</h2>
    {move||if app.info.with(|v|v["ota_configured"]==true){
     view!{
      {toggle(app,"Check automatically",|s|s.auto_update,|s,v|s.auto_update=v)}
      <button class="row action" on:click=move |_|app.start_updates()>"Check for updates"<Arrow/></button>
      <p role="status">{move||app.update.get()}</p>
     }.into_any()
    }else{view!{<p>"In-app updates aren’t enabled on this build."</p>}.into_any()}}
    <p class="small">"Screen and content updates can arrive in the app. Changes to health access, widgets or native features need an app store update."</p>
    <h2 class="rule">"About & privacy"</h2>
    <p>"Burnout saves workouts on this device. No account, ads or tracking. Health readings stay out of your workout file and backups."</p>
    <p class="small">{move||app.info.with(|v|format!("Burnout {} · Interface {}",v["app_version"].as_str().unwrap_or(env!("CARGO_PKG_VERSION")),v["ui_version"].as_str().unwrap_or(env!("CARGO_PKG_VERSION"))))}</p>
    <details><summary>"Font licences"</summary><pre>{include_str!("../fonts/anybody-OFL.txt")}</pre><pre>{include_str!("../fonts/instrument-sans-OFL.txt")}</pre></details>
    }
}
#[component]
fn Health(app: App) -> impl IntoView {
    let status = RwSignal::new(String::new());
    let check = move |request: bool| {
        spawn_local(async move {
            let response = plugin(
                if request {
                    "health_request"
                } else {
                    "health_status"
                },
                json!({}),
            )
            .await;
            let value = match response {
                Ok(v) => v["status"].as_str().unwrap_or("unavailable").to_owned(),
                Err(e) => {
                    app.error(e);
                    "unavailable".into()
                }
            };
            if request {
                let enabled = matches!(value.as_str(), "asked" | "granted" | "partial");
                app.preferences(|s| s.health_enabled = enabled);
            }
            status.try_set(value);
        })
    };
    check(false);
    let settings = move |_| {
        spawn_local(async move {
            if let Err(e) = plugin("health_open_settings", json!({})).await {
                app.error(e)
            }
        })
    };
    let service = move || {
        app.info.with(|v| match v["platform"].as_str() {
            Some("ios") => "Apple Health",
            Some("android") => "Health Connect",
            _ => "Health",
        })
    };
    view! {
    <h2 class="rule">{service}</h2>
    <p>"See heart rate, resting heart rate, active calories and workout time alongside your sets. Burnout only reads these numbers to show them in day details. It never saves them or writes to your health app."</p>
    <p class="small">"Sharing is optional. You can log every workout without it."</p>
    <p role="status">{move||match status.get().as_str(){
     ""=>"Checking availability…",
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
      {manage.then(||view!{<button class="row action" on:click=settings>{if value=="needs_install"{"Get Health Connect"}else{"Manage access"}}<Arrow/></button>
       <button class="action" on:click=move |_|check(false)>"Refresh access"</button>})}
     }
    }}
    }
}
fn share(app: App) {
    let data = app
        .state
        .with_untracked(|s| export(s, now(), env!("CARGO_PKG_VERSION")));
    spawn_local(async move {
        let result = async {
            plugin(
                "share_file",
                json!({"filename":format!("burnout-{}.json",backend::today()),"contents":data?}),
            )
            .await
        }
        .await;
        if let Err(e) = result {
            app.error(e)
        }
    });
}
fn pick(app: App) {
    spawn_local(async move {
        let result = plugin("pick_file", json!({})).await;
        let v = match result {
            Ok(v) => v,
            Err(e) => return app.error(e),
        };
        let Some(text) = v["contents"].as_str() else {
            return;
        };
        match preview_import(text) {
            Ok(preview) => {
                app.preview.set(Some(preview));
                app.push(Route::Import)
            }
            Err(e) => app.error(e),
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
                let prev = app
                    .state
                    .with_untracked(serde_json::to_string)
                    .map_err(|e| e.to_string())?;
                call("save_restore_point", json!({"json":prev})).await?;
            }
            let json = serde_json::to_string(&next).map_err(|e| e.to_string())?;
            call("save_state", json!({"json":json})).await?;
            Ok(())
        }
        .await;
        app.busy.set(false);
        match result {
            Err(e) => app.error(format!("Your workouts haven’t changed. {e}")),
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
            Err(e) => app.error(e),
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
            let result = call("load_restore_point", json!({}))
                .await
                .and_then(|v| backend::decode(v.as_str().ok_or("Restore point unavailable.")?));
            match result {
                Ok(s) => install(app, s, false),
                Err(e) => app.error(e),
            }
        })
    };
    view! {<Header app title="Restore"/><h1>"Undo import?"</h1>
    <p>"Go back to the workouts and settings saved just before your last import. This also removes any changes you made since then."</p>
    <button class="slab danger" on:click=restore>"Restore previous data"</button>
    <button on:click=move |_|app.back()>"Cancel"</button>}
}
