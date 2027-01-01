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
    /// Signed in to a service that keeps names, without having given one.
    fn unnamed(&self) -> bool {
        self.user()
            .and_then(|u| u.name)
            .is_some_and(|n| n.first.is_empty())
    }
    /// The service has not answered yet, so nobody knows what is allowed.
    pub(crate) fn unsure(&self) -> bool {
        matches!(self, Self::Offline | Self::Unknown)
    }
    /// A hint for the interface. The server decides on every request.
    pub(crate) fn may_estimate(&self) -> bool {
        match self {
            Self::SignedIn(me) => me.entitlements.iter().any(|e| e.feature == "estimates"),
            _ => self.unsure(),
        }
    }
}

pub(crate) async fn load(app: App) {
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
/// Only the access and limits, without a sync. Failures keep the last answer.
pub(crate) fn refresh_limits(app: App) {
    let id = move || app.session.with_untracked(|s| s.user().map(|u| u.id));
    let Some(before) = id() else {
        return;
    };
    spawn_local(async move {
        if let Ok(me) = backend::request::<api::Me>("GET", "/v1/me", &()).await
            // Someone may have signed out or switched accounts meanwhile.
            && me.user.id == before
            && id() == Some(before)
        {
            app.session.set(Session::SignedIn(me))
        }
    });
}
pub(crate) fn restore(app: App) {
    spawn_local(async move {
        let info = call("account_info", json!({})).await.unwrap_or_default();
        if info["configured"] != true {
            app.session.set(Session::Unavailable)
        } else if info["signed_in"] == true {
            load(app).await
        } else {
            app.session.set(Session::Guest);
            // The phone may close Burnout while someone reads their email.
            if remembered().is_some() && app.route() == Route::Home {
                app.push(Route::SignIn)
            }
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
    let busy = app.busy.get_untracked();
    app.busy.set(true);
    app.sync.forget();
    let result = call("wipe_account_data", json!({})).await;
    app.busy.set(busy);
    let reply = result?;
    let mut fresh = AppState::default();
    fresh.settings.unit = backend::guessed_unit();
    app.state.set(fresh);
    app.preview.set(None);
    app.meals.clear();
    app.unsaved.set(String::new());
    remember(None);
    if reply["cleanup"] == false {
        // Show this after navigation, which dismisses the previous notice.
        spawn_local(async move {
            app.error(
                "Your diary was removed. Some widget or export data may still be on this phone.",
            );
        });
    }
    Ok(())
}

#[component]
pub(super) fn Welcome(app: App) -> impl IntoView {
    let Active(front) = expect_context::<Active>();
    let figure = RwSignal::new(anim::warm_up());
    let accounts = move || app.session.with(|s| *s != Session::Unavailable);
    view! {
        <div class="screen welcome" tabindex="-1"><div class="col">
            <section class="hero">
                <div class="steps" aria-hidden="true"><i></i><i></i><i></i><i></i></div>
                <div class="mascot"><FigurePlayer animation=figure playing=front/></div>
                <h1>"Train, eat,"<br/>"keep going."</h1>
            </section>
            {move || if accounts() {
                view! {
                    <AuthForm app/>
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

/// A code on its way, kept so that reading the email can’t lose the place.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
struct Pending {
    email: String,
    challenge: String,
    until: i64,
    resend_at: i64,
}
impl Pending {
    fn new(email: String, sent: api::CodeSent) -> Self {
        Self {
            email,
            challenge: sent.challenge,
            until: now() + i64::from(sent.expires_in_s) * 1000,
            resend_at: now() + i64::from(sent.resend_in_s) * 1000,
        }
    }
}
const PENDING: &str = "burnout.pending-code";
fn remember(pending: Option<&Pending>) {
    if let Ok(Some(store)) = window().local_storage() {
        let _ = match pending.and_then(|p| serde_json::to_string(p).ok()) {
            Some(json) => store.set_item(PENDING, &json),
            None => store.remove_item(PENDING),
        };
    }
}
fn remembered() -> Option<Pending> {
    let json = window().local_storage().ok()??.get_item(PENDING).ok()??;
    serde_json::from_str::<Pending>(&json)
        .ok()
        .filter(|p| p.until > now())
}
fn code_problem(e: api::ApiError) -> String {
    if e.code == api::ErrorCode::InvalidCode {
        "That code didn’t work. Check it, or send a new one.".into()
    } else {
        e.message
    }
}

/// Where the code went, a box for each digit, and a way to get another. The
/// boxes are drawn under one real field, so pasting, autofill from Messages or
/// Mail and screen readers all treat the code as a single value.
fn code_entry(
    pending: RwSignal<Option<Pending>>,
    code: RwSignal<String>,
    busy: RwSignal<bool>,
    full: impl Fn() + Copy + 'static,
) -> impl IntoView {
    let field = NodeRef::<leptos::html::Input>::new();
    let focused = RwSignal::new(false);
    field.on_load(|input| {
        let _ = input.focus();
    });
    // Digits are only added or removed at the end, where the next box is.
    let to_end = move || {
        if let Some(input) = field.get_untracked() {
            let end = input.value().len() as u32;
            let _ = input.set_selection_range(end, end);
        }
    };
    let digit = move |i: usize| code.with(|c| c.get(i..=i).map(str::to_owned));
    let next =
        move |i: usize| focused.get() && code.with(|c| c.len().min(api::CODE_DIGITS - 1)) == i;
    view! {
        <p role="status">{move || pending.with(|p| p.as_ref().map(|p| format!("We sent an 8-digit code to {}.", p.email)))}</p>
        <div class="code" class:checking=move || busy.get()>
            <div class="boxes" aria-hidden="true">
                {(0..api::CODE_DIGITS).map(|i| view! {
                    <span class:filled=move || digit(i).is_some() class:next=move || next(i)>
                        {move || digit(i).map(|d| view! { <b>{d}</b> })}
                    </span>
                }).collect_view()}
            </div>
            <input node_ref=field type="text" inputmode="numeric" autocomplete="one-time-code" enterkeyhint="go"
                aria-label="8-digit code" spellcheck="false"
                prop:value=move || code.get()
                on:focus=move |_| { focused.set(true); to_end() }
                on:blur=move |_| focused.set(false)
                on:click=move |_| to_end()
                on:keydown=move |ev| if matches!(ev.key().as_str(), "ArrowLeft" | "ArrowUp" | "Home") { ev.prevent_default() }
                on:input=move |ev| {
                    let input = event_target::<web_sys::HtmlInputElement>(&ev);
                    let typed = input.value();
                    let digits: String = typed.chars().filter(char::is_ascii_digit).take(api::CODE_DIGITS).collect();
                    if digits != typed { input.set_value(&digits) }
                    let done = digits.len() == api::CODE_DIGITS && code.with_untracked(|c| *c != digits);
                    code.set(digits);
                    if done { full() }
                }/>
        </div>
    }
}
fn again(
    app: App,
    pending: RwSignal<Option<Pending>>,
    busy: RwSignal<bool>,
    send: impl Fn() + Copy + 'static,
) -> impl IntoView {
    let wait = move || {
        let clock = app.clock.get();
        pending.with(|p| {
            p.as_ref()
                .map_or(0, |p| (p.resend_at - clock + 999).max(0) / 1000)
        })
    };
    view! {
        <button type="button" class="quiet-btn" disabled=move || busy.get() || wait() != 0 on:click=move |_| send()>
            {move || match wait() { 0 => "Send a new code".into(), s => format!("Send a new code in {s} s") }}</button>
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
fn address(email: RwSignal<String>) -> Option<String> {
    let address = email.get_untracked().trim().to_owned();
    (address.contains('@') && address.len() >= 5).then_some(address)
}

#[component]
pub(super) fn SignIn(app: App) -> impl IntoView {
    view! {
        <Screen app>
            <h1 class="gap-2">"Sign in or create an account"</h1>
            <AuthForm app/>
        </Screen>
    }
}

/// One form for everyone: an email address, then the code sent to it.
/// Showing it must not contact the service on its own.
#[component]
fn AuthForm(app: App) -> impl IntoView {
    let pending = RwSignal::new(remembered());
    let email = RwSignal::new(pending.get_untracked().map(|p| p.email).unwrap_or_default());
    let code = RwSignal::new(String::new());
    let problem = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let mixed = RwSignal::new(false);
    let send = move || {
        if busy.get_untracked() {
            return;
        }
        problem.set(String::new());
        let Some(email) = address(email) else {
            return problem.set("Enter your email address.".into());
        };
        busy.set(true);
        spawn_local(async move {
            let body = api::CodeRequest {
                email: email.clone(),
            };
            match backend::request::<api::CodeSent>("POST", "/v1/auth/code", &body).await {
                Ok(sent) => {
                    let sent = Pending::new(email, sent);
                    remember(Some(&sent));
                    code.try_set(String::new());
                    pending.try_set(Some(sent));
                }
                Err(e) => {
                    problem.try_set(e.message);
                }
            }
            busy.try_set(false);
        });
    };
    let verify = move || {
        let Some(sent) = pending.get_untracked() else {
            return;
        };
        if busy.get_untracked() {
            return;
        }
        problem.set(String::new());
        if code.with_untracked(|c| c.len() != api::CODE_DIGITS) {
            return problem.set("Enter all 8 digits.".into());
        }
        busy.set(true);
        spawn_local(async move {
            let body = api::CodeSignIn {
                challenge: sent.challenge,
                code: code.get_untracked(),
                device: backend::device(),
            };
            match backend::request::<api::AuthResponse>("POST", "/v1/auth/verify", &body).await {
                Err(e) => {
                    if e.code == api::ErrorCode::InvalidCode {
                        code.try_set(String::new());
                    }
                    problem.try_set(code_problem(e));
                }
                Ok(reply) => {
                    // The code is spent, whatever happens next.
                    remember(None);
                    // Never blend two people's diaries.
                    if app.sync.owner().await.is_some_and(|o| o != reply.user.id) {
                        let _ = backend::request::<Value>("POST", "/v1/auth/logout", &()).await;
                        let _ = call("account_forget", json!({})).await;
                        pending.try_set(None);
                        mixed.try_set(true);
                    } else {
                        load(app).await;
                        if app.session.with_untracked(|s| *s == Session::Guest) {
                            // For example, the browser refused the cookie.
                            pending.try_set(None);
                            problem.try_set("Couldn’t keep you signed in. Try again.".into());
                        } else {
                            app.state.update(|s| s.settings.onboarded = true);
                            app.persist();
                            if app.session.with_untracked(Session::unnamed) {
                                app.replace(Route::Name { welcome: true })
                            } else {
                                app.finish_sign_in()
                            }
                        }
                    }
                }
            }
            busy.try_set(false);
        });
    };
    let submit = move || {
        if pending.with_untracked(Option::is_some) {
            verify()
        } else if !mixed.get_untracked() {
            send()
        }
    };
    let clear = move |_| {
        spawn_local(async move {
            match wipe(app).await {
                Ok(()) => {
                    mixed.set(false);
                    send()
                }
                Err(e) => problem.set(e),
            }
        })
    };
    let restart = move |_| {
        remember(None);
        problem.set(String::new());
        mixed.set(false);
        pending.set(None)
    };
    let waiting = Memo::new(move |_| pending.with(Option::is_some));
    view! {
        <form class="form" novalidate on:submit=move |ev| { ev.prevent_default(); submit() }>
            {move || if waiting.get() { code_entry(pending, code, busy, verify).into_any() } else { mail(email).into_any() }}
            <p class="problem" role="alert">{move || problem.get()}</p>
            <Show when=move || mixed.get()>
                <div class="stack" role="alert"><p>"This phone still holds data from a different account. Sign in to that account to keep it, or remove it from this phone and get a new code."</p>
                    <button type="button" class="btn soft" on:click=clear>"Remove it and continue"</button>
                    <button type="button" class="quiet-btn" on:click=restart>"Use a different email"</button></div>
            </Show>
            <Show when=move || !mixed.get()>
                <button class="btn" aria-busy=move || busy.get().to_string() disabled=move || busy.get()>
                    {move || if busy.get() { "One moment…" } else if waiting.get() { "Continue" } else { "Email me a code" }}</button>
            </Show>
            <Show when=move || !waiting.get()>
                <p class="quiet" style="text-align:center;margin-inline:auto">{move || if has_data(app) {
                    "No password needed. What’s already on this phone is added to your account."
                } else { "No password needed. If you’re new, this creates your account." }}</p>
            </Show>
        </form>
        <Show when=move || waiting.get() fallback=move || view! {
            <button class="quiet-btn" on:click=move |_| app.push(Route::Privacy)>"Privacy policy"</button>
        }>
            {again(app, pending, busy, send)}
            <button class="quiet-btn" on:click=restart>"Use a different email"</button>
        </Show>
    }
}
impl App {
    fn finish_sign_in(self) {
        self.home();
        // On a new phone the welcome screen, or the name after it, is the root.
        if self.route() != Route::Home {
            self.begin()
        }
        // The next question says as much, and a notice would cover its top.
        if self.route() == Route::Home {
            self.success("You’re signed in.");
        }
    }
}

/// First and last name. Asked once after signing in, and changed from the
/// account screen.
#[component]
pub(super) fn NameScreen(app: App, welcome: bool) -> impl IntoView {
    let name = app
        .session
        .with_untracked(Session::user)
        .and_then(|u| u.name)
        .unwrap_or_default();
    let first = RwSignal::new(name.first.clone());
    let last = RwSignal::new(name.last.clone());
    let problem = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let typed = move || api::Name {
        first: first.get_untracked(),
        last: last.get_untracked(),
    };
    if !welcome {
        app.guard_form(move || typed() != name);
    }
    let leave = move || {
        if welcome {
            app.finish_sign_in()
        } else {
            app.done()
        }
    };
    let save = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        if busy.get_untracked() {
            return;
        }
        problem.set(String::new());
        let Some(name) = typed().tidy() else {
            return problem.set(if first.with_untracked(|f| f.trim().is_empty()) {
                "Enter your first name.".into()
            } else {
                format!("Use up to {} characters for each name.", api::MAX_NAME)
            });
        };
        busy.set(true);
        spawn_local(async move {
            let reply = backend::request::<api::User>("POST", "/v1/me/name", &name).await;
            // Someone may have moved on while this was being saved.
            let here = busy.try_set(false).is_none();
            match reply {
                Ok(user) => {
                    app.session.update(|s| {
                        if let Session::SignedIn(me) = s
                            && me.user.id == user.id
                        {
                            me.user = user
                        }
                    });
                    if here {
                        leave()
                    }
                }
                Err(e) => {
                    if e.code == api::ErrorCode::SignedOut {
                        app.session.set(Session::Guest);
                    }
                    problem.try_set(e.message);
                }
            }
        });
    };
    let input = |label: &'static str,
                 fill: &'static str,
                 hint: &'static str,
                 value: RwSignal<String>| {
        view! {
            <label class="field"><span>{label}</span>
                <input type="text" autocomplete=fill autocapitalize="words" spellcheck="false" enterkeyhint=hint
                    maxlength=api::MAX_NAME.to_string() prop:value=move || value.get()
                    on:input=move |ev| value.set(event_target_value(&ev))/></label>
        }
    };
    let form = view! {
        <form class="form" novalidate on:submit=save>
            {input("First name", "given-name", "next", first)}
            {input("Last name", "family-name", "done", last)}
            <p class="problem" role="alert">{move || problem.get()}</p>
            <button class="btn" aria-busy=move || busy.get().to_string() disabled=move || busy.get()>
                {move || if busy.get() { "One moment…" } else if welcome { "Continue" } else { "Save" }}</button>
        </form>
    };
    if welcome {
        view! {
            <div class="screen" tabindex="-1"><div class="col">
                <h1 class="title">"What’s your name?"</h1>
                <p class="quiet gap-2">"It’s shown on your account. You can change it any time under You."</p>
                {form}
                <button class="quiet-btn" on:click=move |_| leave()>"Skip for now"</button>
            </div></div>
        }
        .into_any()
    } else {
        view! { <Screen app title="Your name">{form}</Screen> }.into_any()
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

/// The name if there is one, else the address.
pub(crate) fn called(user: &api::User) -> String {
    user.name
        .as_ref()
        .map(api::Name::full)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| user.email.clone())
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
            <div class="who gap-1"><h1>{move || me().map_or_else(|| "Offline".into(), |m| called(&m.user))}</h1>
                {move || me().filter(|m| called(&m.user) != m.user.email).map(|m| view! { <p class="quiet">{m.user.email}</p> })}
                <p class="quiet" role="status">{move || app.sync.status.with(sync_text)}</p></div>
            <div class="rows gap-5">
                <button class="row" on:click=move |_| if app.session.with_untracked(Session::signed_in) {
                    spawn_local(async move { app.sync.run(app).await })
                } else { refresh(app) }>
                    <span>"Sync now"</span></button>
                {move || me().and_then(|m| m.user.name).map(|name| view! {
                    <button class="row" on:click=move |_| app.push(Route::Name { welcome: false })>
                        <span>"Name"</span><span class="end">{if name.first.is_empty() { "Add".into() } else { name.full() }}</span>{icon("next")}</button>
                })}
                <div class="row"><span>"Food estimates"
                    {move || me().is_some_and(|m| m.entitlements.iter().any(|e| e.feature == "estimates" && e.expires_at.is_none()))
                        .then(|| view! { <small>"Lifetime Pro"</small> })}
                </span><span class="end">{move || match me() {
                    Some(m) if m.entitlements.iter().any(|e| e.feature == "estimates") =>
                        format!("{} of {} used today", m.estimates.used, m.estimates.limit),
                    _ => "Not included".into(),
                }}</span></div>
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
    let active = move || app.state.with(burnout_core::sync::active_sets);
    // Drafts never sync, so being in step with the account does not save them.
    let drafted = Memo::new(move |_| app.meals.unsent());
    app.meals.refresh();
    // Send what is left before offering to remove it from the phone.
    spawn_local(async move {
        unsent.try_set(app.sync.flush(app).await);
        busy.try_set(false);
    });
    let leave = move |_| {
        if busy.get_untracked() || app.busy.get_untracked() {
            return;
        }
        if !unsent.get_untracked() && app.sync.unsent(app) {
            unsent.set(true);
            return;
        }
        busy.set(true);
        app.busy.set(true);
        app.sync.pause();
        spawn_local(async move {
            let result = async {
                let logout = backend::request::<Value>("POST", "/v1/auth/logout", &()).await;
                // Native wipe clears the token first. Only the service can
                // clear a browser's HttpOnly session.
                if !backend::native() && logout.is_err_and(|e| e.code != api::ErrorCode::SignedOut)
                {
                    return Err(
                        "Connect to the internet to sign out. Your data is still here.".to_owned(),
                    );
                }
                wipe(app).await
            }
            .await;
            app.busy.set(false);
            match result {
                Ok(()) => {
                    app.session.set(Session::Guest);
                    app.home();
                    app.tab.set(Tab::Train);
                    app.replace(Route::Welcome);
                }
                Err(e) => {
                    busy.try_set(false);
                    app.error(e);
                    app.sync.soon(app);
                }
            }
        });
    };
    view! {
        <SheetHead app title="Sign out?"/>
        <div class="sheet-body">
            <Show when=move || drafted.get() && !app.busy.get()>
                <p>"You have a meal you haven’t finished. It’s only on this device, so signing out deletes it for good. Go back to send it first."</p>
            </Show>
            <p class:gap-3=move || drafted.get() && !app.busy.get()>{move || if app.busy.get() { "Signing out…" } else if busy.get() {
                "Saving your latest changes to your account…"
            } else if active() {
                "Finish your workout first to keep your sets. Signing out now deletes your unfinished workout and any other unsaved changes."
            } else if unsent.get() {
                "Some changes haven’t reached your account. Signing out now deletes them for good. Connect to the internet first to keep them."
            } else if drafted.get() {
                "Everything else is saved to your account. It will be removed from this phone until you sign in again."
            } else { "Everything is saved to your account. It will be removed from this phone until you sign in again." }}</p>
            <div class="stack gap-5">
                <button class="btn" disabled=move || busy.get() on:click=leave>
                    {move || if (unsent.get() || active()) && !busy.get() { "Sign out and lose changes" } else if drafted.get() && !busy.get() { "Sign out and delete draft" } else { "Sign out" }}</button>
                <button class="btn soft" disabled=move || app.busy.get() on:click=move |_| app.back()>"Stay signed in"</button>
            </div>
        </div>
    }
}

#[component]
pub(super) fn Delete(app: App) -> impl IntoView {
    let pending = RwSignal::new(None::<Pending>);
    let code = RwSignal::new(String::new());
    let problem = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let send = move || {
        if busy.get_untracked() {
            return;
        }
        problem.set(String::new());
        busy.set(true);
        spawn_local(async move {
            match backend::request::<api::CodeSent>("POST", "/v1/me/delete-code", &()).await {
                Ok(sent) => {
                    let email = app
                        .session
                        .with_untracked(Session::user)
                        .map_or_else(|| "your email".into(), |u| u.email);
                    code.try_set(String::new());
                    pending.try_set(Some(Pending::new(email, sent)));
                }
                Err(e) => {
                    problem.try_set(e.message);
                }
            }
            busy.try_set(false);
        });
    };
    let submit = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let Some(sent) = pending.get_untracked() else {
            return send();
        };
        if busy.get_untracked() || code.with_untracked(|c| c.len() != api::CODE_DIGITS) {
            return;
        }
        problem.set(String::new());
        busy.set(true);
        spawn_local(async move {
            let body = api::DeleteAccount {
                challenge: sent.challenge,
                code: code.get_untracked(),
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
                Err(e) => {
                    if e.code == api::ErrorCode::InvalidCode {
                        code.try_set(String::new());
                    }
                    problem.try_set(code_problem(e));
                }
            }
            busy.try_set(false);
        });
    };
    let waiting = Memo::new(move |_| pending.with(Option::is_some));
    view! {
        <Screen app title="Delete account">
            <h1 class="gap-2">"This can’t be undone"</h1>
            <p class="gap-3">"Your account, workouts, food diary and custom moves are deleted from the service and from this phone. Export a copy first if you want to keep them."</p>
            <div class="rows gap-4">{link_row(app, "Export a copy", "", Route::Data)}</div>
            <form class="form" novalidate on:submit=submit>
                {move || if waiting.get() { code_entry(pending, code, busy, || ()).into_any() } else {
                    view! { <p class="quiet">"We’ll email you a code to make sure it’s you."</p> }.into_any()
                }}
                <p class="problem" role="alert">{move || problem.get()}</p>
                <button class="btn" aria-busy=move || busy.get().to_string()
                    disabled=move || busy.get() || waiting.get() && code.with(|c| c.len() != api::CODE_DIGITS)>
                    {move || if busy.get() { "One moment…" } else if waiting.get() { "Delete my account" } else { "Email me a code" }}</button>
            </form>
            <Show when=move || waiting.get()>{again(app, pending, busy, send)}</Show>
        </Screen>
    }
}
