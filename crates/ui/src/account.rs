use super::*;
use sync::Status;

#[derive(Clone, PartialEq)]
pub(crate) enum Session {
    /// Still asking the phone.
    Unknown,
    /// This build has no service configured.
    Unavailable,
    Guest,
    /// Signed in, but the service could not be reached yet.
    Offline,
    SignedIn(api::Me),
}
impl Session {
    pub(crate) fn signed_in(&self) -> bool {
        matches!(self, Self::SignedIn(_))
    }
    pub(crate) fn user(&self) -> Option<api::User> {
        match self {
            Self::SignedIn(me) => Some(me.user.clone()),
            _ => None,
        }
    }
    /// A hint for the interface. The server decides on every request.
    pub(crate) fn may_estimate(&self) -> bool {
        match self {
            Self::SignedIn(me) => me.entitlements.iter().any(|e| e.feature == "estimates"),
            Self::Offline | Self::Unknown => true,
            _ => false,
        }
    }
}

async fn load(app: App) {
    match backend::request::<api::Me>("GET", "/v1/me", &()).await {
        Ok(me) => {
            app.session.set(Session::SignedIn(me));
            app.sync.run(app).await;
        }
        Err(e) if e.code == api::ErrorCode::SignedOut => app.session.set(Session::Guest),
        Err(_) => {
            if !app.session.with_untracked(Session::signed_in) {
                app.session.set(Session::Offline)
            }
        }
    }
}
pub(crate) fn refresh(app: App) {
    spawn_local(load(app));
}
pub(crate) fn restore(app: App) {
    spawn_local(async move {
        let info = call("account_info", json!({})).await.unwrap_or_default();
        if info["configured"] != true {
            app.session.set(Session::Unavailable)
        } else if info["signed_in"] == true {
            load(app).await
        } else {
            app.session.set(Session::Guest)
        }
    });
}
fn has_data(app: App) -> bool {
    app.state.with_untracked(|s| {
        !s.workouts.is_empty() || !s.foods.is_empty() || s.exercises.iter().any(|x| x.custom)
    })
}
/// Return to a clean install, keeping nothing of the account on the phone.
async fn wipe(app: App) -> Result<(), String> {
    call("wipe_account_data", json!({})).await?;
    let mut fresh = AppState::default();
    fresh.settings.unit = backend::guessed_unit();
    app.state.set(fresh);
    app.sync.forget();
    app.meals.clear();
    app.unsaved.set(String::new());
    Ok(())
}

#[component]
pub(super) fn Welcome(app: App) -> impl IntoView {
    let accounts = move || app.session.with(|s| *s != Session::Unavailable);
    view! {
        <div class="screen welcome" tabindex="-1"><div class="col">
            <section class="hero">
                <div class="steps" aria-hidden="true"><i></i><i></i><i></i><i></i></div>
                <h1>"Train, eat,"<br/>"keep going."</h1>
            </section>
            {move || if accounts() {
                view! {
                    <AuthForm app create=true/>
                    <div style="flex:1"></div>
                    <button class="quiet-btn" on:click=move |_| app.onboard()>"Continue without an account"</button>
                }.into_any()
            } else {
                view! {
                    <p style="margin:18px 0">"Log your sets, see how each move is done, and keep an eye on what you eat. Everything stays on this phone."</p>
                    <button class="btn" on:click=move |_| app.onboard()>"Get started"</button>
                }.into_any()
            }}
        </div></div>
    }
}

pub(crate) fn units(app: App) -> impl IntoView {
    segments(
        "Weight unit",
        vec![(Unit::Kg, "kg".into()), (Unit::Lb, "lb".into())],
        move || app.state.with(|s| s.settings.unit),
        move |u| app.preferences(|s| s.unit = u),
    )
}

fn secret(
    label: &'static str,
    value: RwSignal<String>,
    autocomplete: &'static str,
) -> impl IntoView {
    let shown = RwSignal::new(false);
    view! {
        <label class="field"><span>{label}</span><span class="peek">
            <input type=move || if shown.get() { "text" } else { "password" } autocomplete=autocomplete
                autocapitalize="off" spellcheck="false" maxlength="128" enterkeyhint="go"
                prop:value=move || value.get() on:input=move |ev| value.set(event_target_value(&ev))/>
            <button type="button" aria-label=move || if shown.get() { "Hide password" } else { "Show password" }
                on:click=move |_| shown.update(|s| *s = !*s)>{move || if shown.get() { "Hide" } else { "Show" }}</button>
        </span></label>
    }
}
fn mail(value: RwSignal<String>) -> impl IntoView {
    view! {
        <label class="field"><span>"Email"</span>
            <input type="email" inputmode="email" autocomplete="username" autocapitalize="off" spellcheck="false"
                maxlength="254" enterkeyhint="next" prop:value=move || value.get()
                on:input=move |ev| value.set(event_target_value(&ev))/></label>
    }
}
const SHORT: &str = "Use at least 10 characters for your password.";

#[component]
pub(super) fn SignIn(app: App, create: bool) -> impl IntoView {
    view! {
        <Screen app>
            <h1 style="margin-top:6px">{if create { "Create your account" } else { "Welcome back" }}</h1>
            <AuthForm app create/>
        </Screen>
    }
}

/// Create an account or sign in, in the same two fields.
#[component]
fn AuthForm(app: App, create: bool) -> impl IntoView {
    let create = RwSignal::new(create);
    let email = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let problem = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let mixed = RwSignal::new(false);
    let reset = RwSignal::new(false);
    // Ask only once someone wants to sign in. Showing this form must not
    // contact the service on its own.
    Effect::new(move |asked: Option<bool>| {
        let asked = asked.unwrap_or(false);
        if create.get() || asked {
            return asked;
        }
        spawn_local(async move {
            if let Ok(c) = backend::request::<api::Config>("GET", "/v1/config", &()).await {
                reset.try_set(c.password_reset);
            }
        });
        true
    });
    let submit = move || {
        if busy.get_untracked() {
            return;
        }
        problem.set(String::new());
        let address = email.get_untracked().trim().to_owned();
        if !address.contains('@') || address.len() < 5 {
            return problem.set("Enter your email address.".into());
        }
        if password.with_untracked(|p| p.is_empty()) {
            return problem.set("Enter your password.".into());
        }
        if create.get_untracked() && password.with_untracked(|p| p.chars().count() < 10) {
            return problem.set(SHORT.into());
        }
        busy.set(true);
        spawn_local(async move {
            let body = api::AuthRequest {
                email: address,
                password: password.get_untracked(),
                device: backend::device(),
            };
            let path = if create.get_untracked() {
                "/v1/auth/register"
            } else {
                "/v1/auth/login"
            };
            match backend::request::<api::AuthResponse>("POST", path, &body).await {
                Err(e) => {
                    busy.set(false);
                    problem.set(e.message)
                }
                Ok(reply) => {
                    // Never blend two people's diaries.
                    if app.sync.owner().await.is_some_and(|o| o != reply.user.id) {
                        let _ = backend::request::<Value>("POST", "/v1/auth/logout", &()).await;
                        let _ = call("account_forget", json!({})).await;
                        busy.set(false);
                        mixed.set(true);
                        return;
                    }
                    load(app).await;
                    busy.set(false);
                    app.state.update(|s| s.settings.onboarded = true);
                    app.persist();
                    app.finish_sign_in();
                }
            }
        });
    };
    let clear = move |_| {
        spawn_local(async move {
            match wipe(app).await {
                Ok(()) => {
                    mixed.set(false);
                    submit()
                }
                Err(e) => problem.set(e),
            }
        })
    };
    let note = move || {
        if has_data(app) {
            "What’s already on this phone is added to your account."
        } else if create.get() {
            "Keeps your workouts and food diary safe, on every device."
        } else {
            "Your workouts and food diary come back when you sign in."
        }
    };
    view! {
        <form class="form" novalidate on:submit=move |ev| { ev.prevent_default(); submit() }>
            {mail(email)}
            {move || secret("Password", password, if create.get() { "new-password" } else { "current-password" })}
            <p class="problem" role="alert">{move || problem.get()}</p>
            <Show when=move || mixed.get()>
                <div class="stack" role="alert"><p>"This phone still holds data from a different account. Sign in to that account to keep it, or remove it from this phone and continue."</p>
                    <button type="button" class="btn soft" on:click=clear>"Remove it and continue"</button></div>
            </Show>
            <button class="btn" aria-busy=move || busy.get().to_string() disabled=move || busy.get()>
                {move || if busy.get() { "One moment…" } else if create.get() { "Create account" } else { "Sign in" }}</button>
            <p class="quiet" style="text-align:center;margin-inline:auto">{note}</p>
        </form>
        <button class="quiet-btn" style="color:var(--ink)" on:click=move |_| { problem.set(String::new()); create.update(|c| *c = !*c) }>
            {move || if create.get() { "I already have an account" } else { "Create an account instead" }}</button>
        <Show when=move || create.get()>
            <button class="quiet-btn" on:click=move |_| app.push(Route::Privacy)>"Privacy policy"</button>
        </Show>
        <Show when=move || !create.get() && reset.get()>
            <button class="quiet-btn" on:click=move |_| app.push(Route::Reset)>"Forgot password"</button>
        </Show>
    }
}
impl App {
    fn finish_sign_in(self) {
        let welcome = self
            .stack
            .with_untracked(|s| s.first().is_some_and(|e| e.route == Route::Welcome));
        self.home();
        if welcome {
            self.replace(Route::Home)
        }
        self.success("You’re signed in.");
    }
}

#[component]
pub(super) fn Reset(app: App) -> impl IntoView {
    let email = RwSignal::new(String::new());
    let code = RwSignal::new(String::new());
    let password = RwSignal::new(String::new());
    let sent = RwSignal::new(false);
    let problem = RwSignal::new(String::new());
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        problem.set(String::new());
        spawn_local(async move {
            let address = email.get_untracked().trim().to_owned();
            if !sent.get_untracked() {
                match backend::request::<Value>(
                    "POST",
                    "/v1/auth/reset/request",
                    &api::ResetRequest { email: address },
                )
                .await
                {
                    Ok(_) => sent.set(true),
                    Err(e) => problem.set(e.message),
                }
                return;
            }
            if password.with_untracked(|p| p.chars().count() < 10) {
                return problem.set(SHORT.into());
            }
            let body = api::ResetConfirm {
                email: address,
                code: code.get_untracked().trim().to_owned(),
                new: password.get_untracked(),
            };
            match backend::request::<Value>("POST", "/v1/auth/reset/confirm", &body).await {
                Ok(_) => {
                    app.back();
                    gloo_timers::callback::Timeout::new(60, move || {
                        app.success("Password changed. Sign in with the new one.")
                    })
                    .forget();
                }
                Err(e) => problem.set(e.message),
            }
        });
    };
    view! {
        <Screen app>
            <h1 style="margin-top:6px">"New password"</h1>
            <p class="quiet" style="margin-top:10px">{move || if sent.get() {
                "If that address has an account, a code is on its way. It works for a short time."
            } else { "We’ll email you a code." }}</p>
            <form class="form" novalidate on:submit=submit>
                {mail(email)}
                <Show when=move || sent.get()>
                    <label class="field"><span>"Code"</span><input type="text" autocomplete="one-time-code" autocapitalize="characters" maxlength="64"
                        on:input=move |ev| code.set(event_target_value(&ev))/></label>
                    {secret("New password", password, "new-password")}
                </Show>
                <p class="problem" role="alert">{move || problem.get()}</p>
                <button class="btn">{move || if sent.get() { "Change password" } else { "Send code" }}</button>
            </form>
        </Screen>
    }
}

pub(crate) fn sync_text(status: &Status) -> String {
    match status {
        Status::Idle => "Ready".into(),
        Status::Busy => "Syncing…".into(),
        Status::Done => "Up to date".into(),
        Status::Offline => "Waiting for a connection".into(),
        Status::Problem(message) => message.clone(),
    }
}

#[component]
pub(super) fn Account(app: App) -> impl IntoView {
    let me = move || {
        app.session.with(|s| match s {
            Session::SignedIn(me) => Some(me.clone()),
            _ => None,
        })
    };
    view! {
        <Screen app title="Account">
            <div class="who" style="margin-top:4px"><h1>{move || me().map(|m| m.user.email).unwrap_or_else(|| "Offline".into())}</h1>
                <p class="quiet" role="status">{move || app.sync.status.with(sync_text)}</p></div>
            <div class="rows" style="margin-top:24px">
                <button class="row" on:click=move |_| spawn_local(async move { app.sync.run(app).await })>
                    <span>"Sync now"</span></button>
                <div class="row"><span>"Food estimates"</span><span class="end">{move || match me() {
                    Some(m) if m.entitlements.iter().any(|e| e.feature == "estimates") =>
                        format!("{} of {} used today", m.estimates.used, m.estimates.limit),
                    _ => "Not included".into(),
                }}</span></div>
                {link_row(app, "Change password", "", Route::Password)}
            </div>
            <div class="group rows">
                <button class="row" on:click=move |_| app.push(Route::SignOut)><span>"Sign out"</span></button>
                <button class="row" on:click=move |_| {
                    spawn_local(async move {
                        match backend::request::<Value>("POST", "/v1/auth/logout-all", &()).await {
                            Ok(_) => { let _ = call("account_forget", json!({})).await; app.session.set(Session::Guest); app.home();
                                app.success("Signed out everywhere. Your data is still on this phone.") }
                            Err(e) => app.error(e.message),
                        }
                    })
                }><span>"Sign out on all devices"<small>"Use this if a phone is lost"</small></span></button>
                <button class="row warn" on:click=move |_| app.push(Route::DeleteAccount)><span>"Delete account"</span></button>
            </div>
        </Screen>
    }
}

#[component]
pub(super) fn SignOut(app: App) -> impl IntoView {
    let busy = RwSignal::new(true);
    let unsent = RwSignal::new(false);
    // Send what is left before offering to remove it from the phone.
    spawn_local(async move {
        app.sync.run(app).await;
        unsent.try_set(app.sync.unsent(app));
        busy.try_set(false);
    });
    let leave = move |_| {
        busy.set(true);
        spawn_local(async move {
            let _ = backend::request::<Value>("POST", "/v1/auth/logout", &()).await;
            let _ = call("account_forget", json!({})).await;
            match wipe(app).await {
                Ok(()) => {
                    app.session.set(Session::Guest);
                    app.home();
                    app.tab.set(Tab::Train);
                    app.replace(Route::Welcome);
                }
                Err(e) => {
                    busy.set(false);
                    app.error(e)
                }
            }
        });
    };
    view! {
        <SheetHead app title="Sign out?"/>
        <div class="sheet-body">
            <p>{move || if busy.get() { "Saving your latest changes to your account…" } else if unsent.get() {
                "Some changes haven’t reached your account. Signing out now deletes them for good. Connect to the internet first to keep them."
            } else { "Everything is saved to your account. It will be removed from this phone until you sign in again." }}</p>
            <div class="stack" style="margin-top:22px">
                <button class="btn" disabled=move || busy.get() on:click=leave>
                    {move || if unsent.get() && !busy.get() { "Sign out and lose changes" } else { "Sign out" }}</button>
                <button class="btn soft" on:click=move |_| app.back()>"Stay signed in"</button>
            </div>
        </div>
    }
}

#[component]
pub(super) fn Password(app: App) -> impl IntoView {
    let current = RwSignal::new(String::new());
    let new = RwSignal::new(String::new());
    let problem = RwSignal::new(String::new());
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        if new.with_untracked(|p| p.chars().count() < 10) {
            return problem.set(SHORT.into());
        }
        spawn_local(async move {
            let body = api::ChangePassword {
                current: current.get_untracked(),
                new: new.get_untracked(),
            };
            match backend::request::<Value>("POST", "/v1/auth/password", &body).await {
                Ok(_) => {
                    app.back();
                    gloo_timers::callback::Timeout::new(60, move || {
                        app.success("Password changed. Other devices are signed out.")
                    })
                    .forget();
                }
                Err(e) => problem.set(e.message),
            }
        });
    };
    view! {
        <Screen app title="Change password">
            <form class="form" novalidate on:submit=submit>
                {secret("Current password", current, "current-password")}
                {secret("New password", new, "new-password")}
                <p class="problem" role="alert">{move || problem.get()}</p>
                <button class="btn">"Change password"</button>
            </form>
        </Screen>
    }
}

#[component]
pub(super) fn Delete(app: App) -> impl IntoView {
    let password = RwSignal::new(String::new());
    let problem = RwSignal::new(String::new());
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        spawn_local(async move {
            let body = api::DeleteAccount {
                password: password.get_untracked(),
            };
            match backend::request::<Value>("DELETE", "/v1/me", &body).await {
                Ok(_) => {
                    let _ = call("account_forget", json!({})).await;
                    match wipe(app).await {
                        Ok(()) => {
                            app.session.set(Session::Guest);
                            app.home();
                            app.tab.set(Tab::Train);
                            app.replace(Route::Welcome);
                        }
                        Err(e) => app.error(e),
                    }
                }
                Err(e) => problem.set(e.message),
            }
        });
    };
    view! {
        <Screen app title="Delete account">
            <h1 style="margin-top:6px">"This can’t be undone"</h1>
            <p style="margin-top:12px">"Your account, workouts, food diary and custom moves are deleted from the service and from this phone. Export a copy first if you want to keep them."</p>
            <div class="rows" style="margin-top:18px">{link_row(app, "Export a copy", "", Route::Data)}</div>
            <form class="form" novalidate on:submit=submit>
                {secret("Your password", password, "current-password")}
                <p class="problem" role="alert">{move || problem.get()}</p>
                <button class="btn" disabled=move || password.with(String::is_empty)>"Delete my account"</button>
            </form>
        </Screen>
    }
}
