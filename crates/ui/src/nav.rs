//! A layered navigation stack. Every screen stays mounted under the one above
//! it, so going back restores its scroll position and a swipe can reveal it.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tab {
    Train,
    Food,
    Activity,
    Moves,
    You,
}

#[derive(Clone, PartialEq)]
pub(crate) enum Route {
    Home,
    Welcome,
    // Screens
    Pick,
    Log,
    Finish(String),
    EditSet(String),
    Detail(String),
    Editor(String),
    SignIn,
    /// Right after signing in, or later from the account screen.
    Name {
        welcome: bool,
    },
    /// Body, goal and suggested targets. Asked once on a new phone.
    Plan {
        welcome: bool,
    },
    PlanStep(plan::Flow),
    Account,
    DeleteAccount,
    Health,
    Data,
    Import,
    Restore,
    About,
    Privacy,
    // Sheets
    Day(String),
    Streak,
    NewExercise(String, bool),
    Food(food::Draft),
    Targets(String),
    Estimates,
    Consent(Option<food::Prepare>),
    Location,
    Weigh,
    /// Everything logged in this many days, as text.
    Numbers(u64),
    FilterMoves(filter::Moves),
    FilterPage(filter::Page),
    PickDay(food::Chosen),
    /// Foods to add again, to this day.
    Again(String),
    SignOut,
}

impl Route {
    pub(crate) fn sheet(&self) -> bool {
        matches!(
            self,
            Route::Day(_)
                | Route::Streak
                | Route::NewExercise(..)
                | Route::Food(_)
                | Route::Targets(_)
                | Route::Estimates
                | Route::Consent(_)
                | Route::Location
                | Route::Weigh
                | Route::Numbers(_)
                | Route::FilterMoves(_)
                | Route::FilterPage(_)
                | Route::PickDay(_)
                | Route::Again(_)
                | Route::SignOut
        )
    }
    /// Screens that open with the ember panel, under light status bar icons.
    pub(crate) fn panel(&self, tab: Tab) -> bool {
        match self {
            Route::Home => matches!(tab, Tab::Train | Tab::Food | Tab::Activity),
            Route::Plan { welcome } => !welcome,
            Route::PlanStep(flow) => flow.panel(),
            Route::Welcome | Route::Log | Route::Finish(_) => true,
            _ => false,
        }
    }
}

#[derive(Clone, PartialEq)]
pub(crate) struct Entry {
    pub key: u32,
    pub route: Route,
    pub guard: burnout_anim_ui::BackGuard,
    /// No longer part of the stack, kept only until its exit has been drawn.
    pub leaving: bool,
    /// Replaced by the screen above: stays put while that slides over it.
    pub swapped: bool,
}

fn history() -> web_sys::History {
    window().history().unwrap()
}

/// How a layer relates to the ones above it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Place {
    Top,
    /// Only sheets above: still visible, not interactive.
    Behind,
    /// A full screen above: parked to the left and hidden.
    Under,
    Leaving,
    Swapped,
}

impl App {
    pub(crate) fn route(self) -> Route {
        self.stack
            .with_untracked(|s| s.iter().rev().find(|e| !e.leaving).unwrap().route.clone())
    }
    pub(crate) fn depth(self) -> usize {
        self.stack
            .with_untracked(|s| s.iter().filter(|e| !e.leaving).count())
    }
    /// The route just below the top one.
    pub(crate) fn beneath(self) -> Option<Route> {
        self.stack.with_untracked(|s| {
            s.iter()
                .rev()
                .filter(|e| !e.leaving)
                .nth(1)
                .map(|e| e.route.clone())
        })
    }
    fn entry(self, route: Route) -> Entry {
        let key = self.next.get_value();
        self.next.set_value(key + 1);
        Entry {
            key,
            route,
            guard: ArcRwSignal::new(None),
            leaving: false,
            swapped: false,
        }
    }
    fn navigation_blocked(self) -> bool {
        self.busy.get_untracked() || self.ota.with_untracked(|o| o.open)
    }
    // Back belongs to the dialog until its exit has finished.
    fn consume_back(self) -> bool {
        if self.busy.get_untracked() || self.ota_locked() {
            return true;
        }
        if self.ota.with_untracked(|o| o.open) {
            self.close_ota();
            return true;
        }
        false
    }
    pub(crate) fn push(self, route: Route) {
        if self.navigation_blocked() {
            return;
        }
        self.dismiss();
        let _ = history().push_state_with_url(&JsValue::NULL, "", None);
        let entry = self.entry(route);
        self.stack.update(|s| s.push(entry));
        focus_screen();
    }
    /// Swap the top screen without adding a step to go back through.
    pub(crate) fn replace(self, route: Route) {
        if self.navigation_blocked() {
            return;
        }
        self.dismiss();
        let entry = self.entry(route);
        let mut old = None;
        self.stack.update(|s| {
            if let Some(e) = s.iter_mut().rev().find(|e| !e.leaving) {
                e.leaving = true;
                e.swapped = true;
                old = Some(e.key);
            }
            s.push(entry);
        });
        if let Some(key) = old {
            self.drop_later(key);
        }
        focus_screen();
    }
    fn drop_later(self, key: u32) {
        gloo_timers::callback::Timeout::new(settle(), move || {
            self.stack.update(|s| s.retain(|e| e.key != key));
        })
        .forget();
    }
    // Each mounted layer owns its guard, including during exit animations.
    fn top_guard(self) -> burnout_anim_ui::BackGuard {
        self.stack
            .with_untracked(|s| s.iter().rev().find(|e| !e.leaving).unwrap().guard.clone())
    }
    pub(crate) fn guard_form(self, changed: impl Fn() -> bool + Send + Sync + 'static) {
        expect_context::<burnout_anim_ui::BackGuard>()
            .set(Some(Callback::new(move |()| changed())));
    }
    pub(crate) fn done(self) {
        if self.navigation_blocked() {
            return;
        }
        self.top_guard().set(None);
        self.confirm.set(false);
        self.restore_focus.set_value(None);
        self.back()
    }
    pub(crate) fn keep_editing(self) {
        self.confirm.set(false);
        let target = self.restore_focus.try_update_value(Option::take).flatten();
        request_animation_frame(move || {
            if let Some(el) = target.filter(|el| el.is_connected()) {
                let _ = el.focus();
            } else {
                focus_screen()
            }
        });
    }
    fn blocked(self) -> bool {
        if self.consume_back() {
            return true;
        }
        if self.confirm.get_untracked() {
            self.keep_editing();
            return true;
        }
        if self
            .top_guard()
            .get_untracked()
            .is_some_and(|guard| guard.run(()))
        {
            let focus = document()
                .active_element()
                .filter(|el| {
                    el.closest(".layer").ok().flatten().is_some()
                        && !el.has_attribute("aria-hidden")
                })
                .and_then(|el| el.dyn_into().ok());
            self.restore_focus.set_value(focus);
            self.confirm.set(true);
            focus_screen();
            return true;
        }
        false
    }
    pub(crate) fn pop(self) {
        let swiped = backend::swiped();
        if self.blocked() {
            // Popstate has already consumed the entry. Put it back if we stayed.
            let _ = history().push_state_with_url(&JsValue::NULL, "", None);
            return;
        }
        if self.depth() > 1 {
            self.dismiss();
            let leaving = self.route();
            let below = self.beneath();
            let exiting = matches!(leaving, Route::Pick | Route::Log) && below != Some(Route::Log);
            if exiting
                && self.state.with_untracked(|s| {
                    s.active.as_ref().is_some_and(|a| a.workout.sets.is_empty())
                })
            {
                self.change(|s| {
                    s.finish(now());
                    Ok(())
                });
            }
            let mut key = None;
            self.stack.update(|s| {
                if let Some(entry) = s.iter_mut().rev().find(|e| !e.leaving) {
                    entry.leaving = true;
                    key = Some(entry.key);
                }
                if swiped {
                    s.retain(|e| !e.leaving);
                }
            });
            if let Some(key) = key.filter(|_| !swiped) {
                self.drop_later(key);
            }
            focus_screen();
        } else if self.tab.get_untracked() != Tab::Train {
            self.tab.set(Tab::Train);
            focus_screen();
        }
    }
    pub(crate) fn back(self) {
        if !self.consume_back() && history().back().is_err() {
            self.pop()
        }
    }
    /// Close everything above the tabs.
    pub(crate) fn home(self) {
        if self.navigation_blocked() {
            return;
        }
        self.dismiss();
        let steps = self.depth() - 1;
        if steps == 0 {
            return;
        }
        let mut keys = vec![];
        self.stack.update(|s| {
            let count = s.len();
            for (i, e) in s.iter_mut().enumerate().skip(1) {
                e.leaving = true;
                // Only the top screen needs to be seen leaving.
                if i + 1 == count {
                    keys.push(e.key);
                }
            }
            s.retain(|e| !e.leaving || keys.contains(&e.key));
        });
        for key in keys {
            self.drop_later(key);
        }
        self.quiet.set_value(true);
        let _ = history().go_with_delta(-(steps as i32));
        focus_screen();
    }
    pub(crate) fn go(self, tab: Tab) {
        if self.navigation_blocked() {
            return;
        }
        let from = self.tab.get_untracked();
        if from == tab {
            backend::scroll_top();
            return;
        }
        self.dismiss();
        // Back from any tab leads to Train, then out of the app.
        match (from, tab) {
            (Tab::Train, _) => {
                let _ = history().push_state_with_url(&JsValue::NULL, "", None);
                self.tab.set(tab);
            }
            (_, Tab::Train) => {
                let _ = history().back();
            }
            _ => self.tab.set(tab),
        }
        self.tap("tap");
        focus_screen();
    }
    pub(crate) fn place(self, key: u32) -> Memo<Place> {
        Memo::new(move |_| {
            self.stack.with(|s| {
                let Some(at) = s.iter().position(|e| e.key == key) else {
                    return Place::Leaving;
                };
                if s[at].swapped {
                    return Place::Swapped;
                }
                if s[at].leaving {
                    return Place::Leaving;
                }
                let above = || s[at + 1..].iter().filter(|e| !e.leaving);
                if above().any(|e| !e.route.sheet()) {
                    Place::Under
                } else if above().next().is_some() {
                    Place::Behind
                } else {
                    Place::Top
                }
            })
        })
    }
}

/// True while the enclosing layer is on top and at rest. Figures pause otherwise.
#[derive(Clone, Copy)]
pub(crate) struct Active(pub Signal<bool>);

pub(crate) fn listen(app: App) {
    let pop = Closure::<dyn Fn()>::new(move || {
        if app.quiet.get_value() {
            app.quiet.set_value(false);
            return;
        }
        app.pop()
    });
    window().set_onpopstate(Some(pop.as_ref().unchecked_ref()));
    pop.forget();

    let Ok(platform) = js_sys::Reflect::get(&window(), &"BurnoutPlatform".into()) else {
        return;
    };
    let swipeable = Closure::<dyn Fn() -> bool>::new(move || {
        app.depth() > 1
            && !app.route().sheet()
            && !app.navigation_blocked()
            && !app.confirm.get_untracked()
    });
    let _ = js_sys::Reflect::set(&platform, &"swipeable".into(), &swipeable.into_js_value());
    // Android backgrounds the task only on an explicit false. Use the same
    // history path as the toolbar so pop() can guard edits and dismiss sheets.
    let back = Closure::<dyn Fn() -> bool>::new(move || {
        if app.consume_back() {
            return true;
        }
        if app.depth() == 1 {
            match app.tab.get_untracked() {
                Tab::Train => return false,
                Tab::Food if app.meals.composing.get_untracked() => {
                    app.meals.close_composer();
                    return true;
                }
                _ => {}
            }
        }
        app.back();
        true
    });
    let _ = js_sys::Reflect::set(&platform, &"androidBack".into(), &back.into_js_value());
}
