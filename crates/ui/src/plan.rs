//! Height, weight and a goal, and the daily targets that follow from them.
use super::*;

const LB: f64 = 453.592_37;

/// One decimal, unlike the half kilograms and whole pounds of gym weights.
pub(crate) fn body_weight(grams: u32, unit: Unit) -> String {
    let tenths = match unit {
        Unit::Kg => (f64::from(grams) / 100.).round(),
        Unit::Lb => (f64::from(grams) / LB * 10.).round(),
    } as u32;
    if tenths.is_multiple_of(10) {
        (tenths / 10).to_string()
    } else {
        format!("{}.{}", tenths / 10, tenths % 10)
    }
}
fn number(text: &str) -> Option<f64> {
    let value = text.trim().replace(',', ".").parse::<f64>().ok()?;
    value.is_finite().then_some(value)
}
/// Text that still shows the stored weight keeps its exact grams.
pub(crate) fn read_weight(text: &str, unit: Unit, stored: Option<u32>) -> Result<u32, String> {
    if let Some(grams) = stored.filter(|g| body_weight(*g, unit) == text.trim()) {
        return Ok(grams);
    }
    number(text)
        .map(|v| (v * if unit == Unit::Kg { 1000. } else { LB }).round())
        .filter(|g| {
            (f64::from(*BODY_WEIGHT_G.start())..=f64::from(*BODY_WEIGHT_G.end())).contains(g)
        })
        .map(|g| g as u32)
        .ok_or_else(|| format!("Check your weight in {}.", unit.label()))
}
fn feet(mm: u32) -> (u32, u32) {
    let inches = (f64::from(mm) / 25.4).round() as u32;
    (inches / 12, inches % 12)
}

/// Shared by every question. It lives with the first screen of the flow, which
/// stays mounted under the others.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Form {
    base: StoredValue<Body>,
    cm: RwSignal<String>,
    feet: RwSignal<String>,
    inches: RwSignal<String>,
    weight: RwSignal<String>,
    born: RwSignal<String>,
    sex: RwSignal<Option<Sex>>,
    activity: RwSignal<Activity>,
    goal: RwSignal<Goal>,
}
impl Form {
    fn new(body: Body, units: Units) -> Self {
        let form = Self {
            cm: RwSignal::new(String::new()),
            feet: RwSignal::new(String::new()),
            inches: RwSignal::new(String::new()),
            weight: RwSignal::new(String::new()),
            born: RwSignal::new(body.birth_year.map(|y| y.to_string()).unwrap_or_default()),
            sex: RwSignal::new(body.sex),
            activity: RwSignal::new(body.activity),
            goal: RwSignal::new(body.goal),
            base: StoredValue::new(body.clone()),
        };
        form.show(body.height_mm, body.weight(), units);
        form
    }
    fn show(self, height: Option<u32>, weight: Option<u32>, units: Units) {
        if let Some(mm) = height {
            self.cm.set(((mm + 5) / 10).to_string());
            let (ft, inch) = feet(mm);
            self.feet.set(ft.to_string());
            self.inches.set(inch.to_string());
        }
        if let Some(g) = weight {
            self.weight.set(body_weight(g, units.0));
        }
    }
    fn height(self, unit: HeightUnit) -> Result<u32, String> {
        let stored = self.base.with_value(|b| b.height_mm);
        let mm = match unit {
            HeightUnit::Cm => {
                let text = self.cm.get();
                let same = stored.filter(|mm| ((mm + 5) / 10).to_string() == text.trim());
                same.map(f64::from).or_else(|| Some(number(&text)? * 10.))
            }
            HeightUnit::Ft => {
                let (ft, inch) = (self.feet.get(), self.inches.get());
                let typed = || {
                    let inch = if inch.trim().is_empty() {
                        0.
                    } else {
                        number(&inch).filter(|v| (0. ..12.).contains(v))?
                    };
                    Some((number(&ft)?, inch))
                };
                typed().map(|(ft, inch)| {
                    stored
                        .filter(|mm| feet(*mm) == (ft as u32, inch as u32) && inch.fract() == 0.)
                        .map_or((ft * 12. + inch) * 25.4, f64::from)
                })
            }
        };
        mm.map(f64::round)
            .filter(|mm| (f64::from(*HEIGHT_MM.start())..=f64::from(*HEIGHT_MM.end())).contains(mm))
            .map(|mm| mm as u32)
            .ok_or_else(|| "Check your height.".into())
    }
    fn read(self, units: Units, today: &str) -> Result<Body, String> {
        let mut body = self.base.get_value();
        let latest = body.weight();
        body.height_mm = Some(self.height(units.1)?);
        let grams = read_weight(&self.weight.get(), units.0, latest)?;
        if latest != Some(grams) {
            body.weigh(today, grams)?;
        }
        let year = today.get(..4).and_then(|y| y.parse::<i32>().ok());
        body.birth_year = Some(
            self.born
                .get()
                .trim()
                .parse::<i32>()
                .ok()
                // The terms ask for sixteen.
                .filter(|y| year.is_some_and(|now| (16..=110).contains(&(now - y))))
                .ok_or("Enter the year you were born, like 1995.")?,
        );
        body.sex = self.sex.get();
        body.activity = self.activity.get();
        body.goal = self.goal.get();
        Ok(body)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Step {
    Goal,
    Body,
    Activity,
    Plan,
}
/// One question. In the welcome flow each leads to the next. From You they are
/// opened one at a time.
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Flow {
    form: Form,
    step: Step,
    welcome: bool,
}

impl Flow {
    /// Only the result opens with the ember panel.
    pub(crate) fn panel(&self) -> bool {
        self.step == Step::Plan
    }
}

/// Both come from You. Nothing here keeps a unit of its own.
type Units = (Unit, HeightUnit);
fn units_of(app: App) -> Units {
    app.state
        .with(|s| (s.settings.unit, s.settings.height_unit()))
}
fn read(app: App, form: Form) -> Result<Body, String> {
    form.read(units_of(app), &app.date.get())
}
/// On a new phone the units are part of the question. Carry what was typed
/// over to the other ones.
fn choose_unit(app: App, form: Form, next: Unit) {
    let old = untrack(|| units_of(app));
    if old.0 == next {
        return;
    }
    let (height, weight) = untrack(|| {
        let latest = form.base.with_value(Body::weight);
        (
            form.height(old.1).ok(),
            read_weight(&form.weight.get(), old.0, latest).ok(),
        )
    });
    app.preferences(|s| {
        s.unit = next;
        // Say which one it is. Left out, another phone would keep its own.
        s.height_unit = None;
        s.height_unit = Some(s.height_unit());
    });
    form.show(height, weight, untrack(|| units_of(app)));
}
impl App {
    /// Leave the questions for the diary, whichever of them is open.
    fn planned(self) {
        self.home();
        if self.route() != Route::Home {
            self.replace(Route::Home)
        }
    }
    fn save_plan(self, form: Form, targets: bool) -> Result<(), String> {
        let mut body = untrack(|| read(self, form))?;
        let today = self.date.get_untracked();
        let typed = form
            .base
            .with_value(|old| old.weights != body.weights)
            .then(|| body.weights.get(&today).copied())
            .flatten();
        if self.change(|s| {
            // Weigh-ins may have synced since the form opened.
            body.weights = s.body().weights;
            if let Some(grams) = typed {
                body.weigh(&today, grams)?;
            }
            let plan = body.plan(&today);
            s.settings.body = Some(body);
            if let Some(plan) = plan.filter(|_| targets) {
                s.use_plan(plan)
            }
            Ok(())
        }) {
            self.tap("success");
            Ok(())
        } else {
            Err("Couldn’t save this. Try again.".into())
        }
    }
}

/// Asked once on a new phone. Afterwards the same answers open as a summary.
#[component]
pub(super) fn PlanScreen(app: App, welcome: bool) -> impl IntoView {
    let units = untrack(|| units_of(app));
    let form = Form::new(app.state.with_untracked(AppState::body), units);
    if welcome {
        let flow = Flow {
            form,
            step: Step::Goal,
            welcome,
        };
        view! { <Question app flow/> }.into_any()
    } else {
        view! { <Summary app form/> }.into_any()
    }
}

#[component]
fn Summary(app: App, form: Form) -> impl IntoView {
    let first = untrack(|| units_of(app));
    let typed = move || {
        untrack(|| {
            [form.cm, form.feet, form.inches, form.weight, form.born].map(|field| field.get())
        })
    };
    let before = StoredValue::new(typed());
    app.guard_form(move || {
        untrack(|| {
            // Changing units alone rewrites the fields and loses nothing.
            let text = if units_of(app) == first {
                before.with_value(|b| *b != typed())
            } else {
                read(app, form).is_ok_and(|b| form.base.with_value(|old| *old != b))
            };
            text || form.base.with_value(|b| {
                (form.sex.get(), form.activity.get(), form.goal.get())
                    != (b.sex, b.activity, b.goal)
            })
        })
    });
    let problem = RwSignal::new(String::new());
    let save = move |targets| match app.save_plan(form, targets) {
        Ok(()) => app.done(),
        Err(e) => problem.set(e),
    };
    let open = move |step| {
        app.push(Route::PlanStep(Flow {
            form,
            step,
            welcome: false,
        }))
    };
    let details = move || {
        let (unit, tall) = units_of(app);
        let height = form.height(tall).ok().map(|mm| match tall {
            HeightUnit::Cm => format!("{} cm", (mm + 5) / 10),
            HeightUnit::Ft => format!("{}′ {}″", feet(mm).0, feet(mm).1),
        });
        let weight = Some(form.weight.get())
            .filter(|w| !w.trim().is_empty())
            .map(|w| format!("{} {}", w.trim(), unit.label()));
        match (height, weight) {
            (Some(h), Some(w)) => format!("{h}, {w}"),
            _ => "Add".into(),
        }
    };
    view! {
        <div class="screen plan" tabindex="-1"><div class="col">
            <div class="strip" aria-hidden="true"></div>
            <section class="hero">
                <div class="top"><button class="icon" aria-label="Back" on:click=move |_| app.back()>{icon("back")}</button></div>
                {outcome(app, form)}
            </section>
            {balance(app, form)}
            <div class="rows gap-4">
                <button class="row" on:click=move |_| open(Step::Goal)><span>"Goal"</span><span class="end">{move || goal_name(form.goal.get())}</span>{icon("next")}</button>
                <button class="row" on:click=move |_| open(Step::Body)><span>"Body"</span><span class="end">{details}</span>{icon("next")}</button>
                <button class="row" on:click=move |_| open(Step::Activity)><span>"Activity"</span><span class="end">{move || activity_name(form.activity.get())}</span>{icon("next")}</button>
            </div>
            {caveat()}
            <div class="stick">
                <p class="problem" role="alert">{move || problem.get()}</p>
                <button class="btn" on:click=move |_| save(true)>"Use these targets"</button>
            </div>
            <button class="quiet-btn" on:click=move |_| save(false)>"Save without changing targets"</button>
        </div></div>
    }
}

fn goal_name(goal: Goal) -> &'static str {
    match goal {
        Goal::Lose => "Lose weight",
        Goal::Keep => "Stay where I am",
        Goal::Gain => "Build muscle",
    }
}
fn activity_name(activity: Activity) -> &'static str {
    match activity {
        Activity::Low => "Mostly sitting",
        Activity::Light => "Lightly active",
        Activity::Medium => "Active",
        Activity::High => "Very active",
    }
}
fn caveat() -> impl IntoView {
    view! { <p class="quiet gap-3 caveat">"Based on the Mifflin-St Jeor formula. It’s a starting point, not medical advice. If you’re pregnant, have a health condition or have had an eating disorder, ask a professional instead."</p> }
}

/// The two numbers everything else leads to.
fn outcome(app: App, form: Form) -> impl IntoView {
    let plan = Memo::new(move |_| read(app, form).ok().and_then(|b| b.plan(&app.date.get())));
    let start = plan.get_untracked();
    let kcal = rolling(start.map_or(0., |p| f64::from(p.kcal)), move || {
        plan.get().map_or(0., |p| f64::from(p.kcal))
    });
    view! {
        <h1>"Your plan"</h1>
        <div class="sum" role="status"><span class="num">{move || if plan.get().is_some() { thousands(kcal.get().round() as u32) } else { "–".into() }}</span>"kcal a day"</div>
        <p class="protein">{move || match plan.get() {
            Some(p) => view! { <b>{format!("{} g", p.protein_mg / 1000)}</b>" of protein" }.into_any(),
            None => "Add your height, weight and birth year.".into_any(),
        }}</p>
    }
}

/// Energy out next to energy in, and what the gap comes to.
fn balance(app: App, form: Form) -> impl IntoView {
    let plan = Memo::new(move |_| read(app, form).ok().and_then(|b| b.plan(&app.date.get())));
    move || {
        plan.get().map(|p| {
            let most = f64::from(p.burn.max(p.kcal));
            let share = |v: u32| format!("width:{:.1}%", f64::from(v) / most * 100.);
            // A kilogram of body weight holds about 7,700 kcal.
            let grams = p.burn.abs_diff(p.kcal) * 7 * 1000 / 7700;
            let unit = units_of(app).0;
            let pace = format!("{} {} a week", body_weight(grams, unit), unit.label());
            let note = match (p.caution, form.goal.get()) {
                (Some(Caution::Underweight), _) => "Your weight is already low for your height, so this keeps it steady. Talk to a doctor before losing more.".to_owned(),
                (Some(Caution::Underage), _) => "You’re still growing, so this keeps your weight steady. Talk to a doctor before trying to lose weight.".into(),
                (_, Goal::Lose) if grams < 100 => "Your body needs nearly all of this, so expect slow change.".into(),
                (_, Goal::Lose) => format!("At this pace you’d lose about {pace}."),
                (_, Goal::Gain) => format!("At this pace you’d gain about {pace}."),
                (_, Goal::Keep) => "This keeps your weight about where it is.".into(),
            };
            view! {
                <div class="balance">
                    <div><span>"You use"</span><i class="out" style=share(p.burn)></i><b class="tnum">{thousands(p.burn)}</b></div>
                    <div><span>"You eat"</span><i class="in" style=share(p.kcal)></i><b class="tnum">{thousands(p.kcal)}</b></div>
                    <p class="quiet">{note}</p>
                </div>
            }
        })
    }
}

/// Large answers, each with a small drawing of what it means.
fn choices<T: Copy + PartialEq + Send + Sync + 'static>(
    app: App,
    label: &'static str,
    value: RwSignal<T>,
    options: Vec<(T, &'static str, &'static str, AnyView)>,
) -> impl IntoView {
    view! {
        <div class="choices" role="radiogroup" aria-label=label>
            {options.into_iter().map(|(option, name, about, art)| view! {
                <button type="button" role="radio" aria-checked=move || (value.get() == option).to_string()
                    on:click=move |_| { value.set(option); app.tap("tap") }>
                    <span class="art" aria-hidden="true">{art}</span>
                    <span><strong>{name}</strong><small>{about}</small></span>
                    <span class="tick" aria-hidden="true">{icon("check")}</span></button>
            }).collect_view()}
        </div>
    }
}
fn slope(path: &'static str) -> AnyView {
    view! { <svg viewBox="0 0 40 40"><path d=path/></svg> }.into_any()
}
fn level(lit: usize) -> AnyView {
    view! { <span class="level">{(0..4).map(|i| view! { <i class:on=move || i < lit></i> }).collect_view()}</span> }.into_any()
}

#[component]
pub(super) fn Question(app: App, flow: Flow) -> impl IntoView {
    let Flow {
        form,
        step,
        welcome,
    } = flow;
    let problem = RwSignal::new(String::new());
    let go = move |step| app.push(Route::PlanStep(Flow { step, ..flow }));
    let next = move || {
        problem.set(String::new());
        if step == Step::Body
            && let Err(e) = untrack(|| read(app, form))
        {
            return problem.set(e);
        }
        if !welcome {
            return app.back();
        }
        match step {
            Step::Goal => go(Step::Body),
            Step::Body => go(Step::Activity),
            Step::Activity => go(Step::Plan),
            Step::Plan => match app.save_plan(form, true) {
                Ok(()) => app.planned(),
                Err(e) => problem.set(e),
            },
        }
    };
    let head = view! {
        <header class="steps-bar">
            {if welcome && step == Step::Goal { view! { <span></span> }.into_any() } else {
                view! { <button class="icon" aria-label="Back" on:click=move |_| app.back()>{icon("back")}</button> }.into_any() }}
            {if welcome {
                view! { <span class="progress" role="img" aria-label=format!("Step {} of 4", step as u8 + 1)>
                    {(0..4u8).map(|i| view! { <i class:on=i <= step as u8></i> }).collect_view()}</span>
                    <span></span> }.into_any()
            } else {
                view! { <span></span><span></span> }.into_any()
            }}
        </header>
    };
    let body = match step {
        Step::Goal => view! {
            <h1>"What’s your goal?"</h1>
            {choices(app, "Goal", form.goal, vec![
                (Goal::Lose, goal_name(Goal::Lose), "Eat a little less than you use", slope("M6 11C16 11 20 29 34 29")),
                (Goal::Keep, goal_name(Goal::Keep), "Eat about as much as you use", slope("M6 20C13 14 27 26 34 20")),
                (Goal::Gain, goal_name(Goal::Gain), "Eat slightly more, with enough protein", slope("M6 29C20 29 24 11 34 11")),
            ])}
        }.into_any(),
        Step::Body => view! { <h1>"About you"</h1>{measures(app, form, welcome)} }.into_any(),
        Step::Activity => view! {
            <h1>"How active are you?"</h1>
            {choices(app, "Activity", form.activity, vec![
                (Activity::Low, activity_name(Activity::Low), "Little exercise", level(1)),
                (Activity::Light, activity_name(Activity::Light), "Exercise one to three days a week", level(2)),
                (Activity::Medium, activity_name(Activity::Medium), "Exercise three to five days a week", level(3)),
                (Activity::High, activity_name(Activity::High), "Hard exercise most days, or physical work", level(4)),
            ])}
        }.into_any(),
        Step::Plan => view! { {balance(app, form)}{caveat()} }.into_any(),
    };
    let last = step == Step::Plan;
    view! {
        <div class="screen plan" tabindex="-1"><div class="col">
            {if last {
                view! { <div class="strip" aria-hidden="true"></div><section class="hero">{head}{outcome(app, form)}</section> }.into_any()
            } else { head.into_any() }}
            <form class="question" novalidate on:submit=move |ev| { ev.prevent_default(); next() }>
                {body}
                <div class="stick">
                    <p class="problem" role="alert">{move || problem.get()}</p>
                    <div class="duo">
                    {welcome.then(|| view! { <button type="button" class="btn soft" on:click=move |_| app.planned()>"Skip for now"</button> })}
                    <button class="btn">{if last { "Use targets" } else if welcome { "Continue" } else { "Done" }}</button>
                    </div>
                </div>
            </form>
        </div></div>
    }
}

fn measures(app: App, form: Form, welcome: bool) -> impl IntoView {
    let centimetres = Memo::new(move |_| units_of(app).1 == HeightUnit::Cm);
    let kilograms = Memo::new(move |_| units_of(app).0 == Unit::Kg);
    let input = move |name: &'static str, suffix: &'static str, value: RwSignal<String>| {
        view! {
            <label><input type="text" aria-label=name inputmode="decimal" maxlength="5" autocomplete="off" enterkeyhint="done" placeholder="–"
                    size=move || value.with(|v| v.chars().count().clamp(1, 5)).to_string()
                    prop:value=move || value.get() on:input=move |ev| value.set(event_target_value(&ev))
                    on:focus=move |ev| { event_target::<web_sys::HtmlInputElement>(&ev).select() }/>
                <em aria-hidden="true">{suffix}</em></label>
        }
    };
    let whole = |v: i32| v.to_string();
    view! {
        {welcome.then(|| segments("Units", vec![(Unit::Kg, "kg, cm".into()), (Unit::Lb, "lb, ft".into())],
            move || units_of(app).0, move |u| choose_unit(app, form, u)))}
        {move || if centimetres.get() {
            view! { <div class="measure"><h2>"Height"</h2><div class="typed">{input("Height", "cm", form.cm)}</div>
                {ruler(Gauge { min: 100, max: 250, start: 170, major: 10, name: whole },
                    move || number(&form.cm.get()), move |i| form.cm.set(i.to_string()))}</div> }.into_any()
        } else {
            view! { <div class="measure"><h2>"Height"</h2><div class="typed">{input("Height", "ft", form.feet)}{input("Inches", "in", form.inches)}</div>
                {ruler(Gauge { min: 36, max: 96, start: 67, major: 12, name: |i| format!("{}′", i / 12) },
                    move || number(&form.feet.get()).map(|ft| ft * 12. + number(&form.inches.get()).unwrap_or(0.)),
                    move |i| { form.feet.set((i / 12).to_string()); form.inches.set((i % 12).to_string()) })}</div> }.into_any()
        }}
        {move || if kilograms.get() {
            view! { <div class="measure"><h2>"Weight"</h2><div class="typed">{input("Weight", "kg", form.weight)}</div>
                {ruler(Gauge { min: 50, max: 500, start: 140, major: 10, name: |i| (i / 2).to_string() },
                    move || number(&form.weight.get()).map(|v| v * 2.), move |i| form.weight.set(body_weight(i as u32 * 500, Unit::Kg)))}</div> }.into_any()
        } else {
            view! { <div class="measure"><h2>"Weight"</h2><div class="typed">{input("Weight", "lb", form.weight)}</div>
                {ruler(Gauge { min: 60, max: 600, start: 155, major: 10, name: whole },
                    move || number(&form.weight.get()), move |i| form.weight.set(i.to_string()))}</div> }.into_any()
        }}
        <div class="measure flat"><h2>"Birth year"</h2><div class="typed">{input("Birth year", "", form.born)}</div></div>
        <div class="measure flat"><h2>"Sex"<small>"Only for the formula"</small></h2>
            {segments("Sex", vec![(Some(Sex::Female), "Female".into()), (Some(Sex::Male), "Male".into()), (None, "Skip".into())],
                move || form.sex.get(), move |v| form.sex.set(v))}</div>
    }
}

#[derive(Clone, Copy)]
struct Gauge {
    min: i32,
    max: i32,
    /// Where an empty ruler rests. It counts only once someone moves it.
    start: i32,
    major: i32,
    name: fn(i32) -> String,
}
/// Pixels between two marks. Matches `--mark`.
const MARK: f64 = 8.;

/// A tape to slide under a needle. The number above it is a normal field, so
/// typing, screen readers and exact values do not depend on this.
fn ruler(
    gauge: Gauge,
    get: impl Fn() -> Option<f64> + Copy + Send + Sync + 'static,
    set: impl Fn(i32) + Copy + 'static,
) -> impl IntoView {
    let tape = NodeRef::<leptos::html::Div>::new();
    // Placing the tape scrolls it too. Only a finger may change the number.
    let touched = StoredValue::new(false);
    let (min, max) = (f64::from(gauge.min), f64::from(gauge.max));
    let place = move |at: f64| {
        if let Some(el) = tape.get_untracked() {
            let left = ((at.clamp(min, max) - min) * MARK).round() as i32;
            if (el.scroll_left() - left).abs() > MARK as i32 / 2 {
                el.set_scroll_left(left)
            }
        }
    };
    tape.on_load(move |_| {
        request_animation_frame(move || {
            place(untrack(get).unwrap_or(f64::from(gauge.start)));
        })
    });
    Effect::new(move |_| {
        if let Some(at) = get() {
            place(at)
        }
    });
    let moved = move |_| {
        if !touched.get_value() {
            return;
        }
        let Some(el) = tape.get_untracked() else {
            return;
        };
        let at = (f64::from(el.scroll_left()) / MARK).round() + min;
        // Typed values between two marks stay as they are.
        if untrack(get).is_none_or(|v| (v.clamp(min, max) - at).abs() > 0.5) {
            set(at as i32)
        }
    };
    let hold = move || touched.set_value(true);
    view! {
        <div class="ruler" aria-hidden="true">
            <div class="tape" tabindex="-1" node_ref=tape on:scroll=moved
                on:pointerdown=move |_| hold() on:touchstart=move |_| hold() on:wheel=move |_| hold()>
                <div style=format!("width:{}px;--major:{}", (max - min) * MARK, gauge.major)>
                    {(gauge.min..=gauge.max).filter(|i| i % gauge.major == 0).map(|i| view! {
                        <small style=format!("left:{}px", f64::from(i - gauge.min) * MARK)>{(gauge.name)(i)}</small> }).collect_view()}
                </div>
            </div>
        </div>
    }
}

/// Today's weight, and the last few in case one needs to go.
#[component]
pub(super) fn Weigh(app: App) -> impl IntoView {
    let unit = app.state.with_untracked(|s| s.settings.unit);
    let latest = app.state.with_untracked(|s| s.body().weight());
    let initial = latest.map(|g| body_weight(g, unit)).unwrap_or_default();
    let text = RwSignal::new(initial.clone());
    let problem = RwSignal::new(String::new());
    app.guard_form(move || text.with_untracked(|t| *t != initial));
    let save = move |ev: web_sys::SubmitEvent| {
        ev.prevent_default();
        let grams = match read_weight(&text.get_untracked(), unit, latest) {
            Ok(g) => g,
            Err(e) => return problem.set(e),
        };
        let today = app.date.get_untracked();
        let followed = app.state.with_untracked(|s| s.follows_plan(&today));
        if !app.change(|s| s.settings.body.get_or_insert_default().weigh(&today, grams)) {
            return;
        }
        app.tap("success");
        app.done();
        // Offer new targets, but only to people who took the suggested ones.
        let next = app
            .state
            .with_untracked(|s| s.body().plan(&today).filter(|p| !s.uses(*p)));
        if let Some(plan) = next.filter(|_| followed) {
            gloo_timers::callback::Timeout::new(60, move || {
                app.offer(
                    format!(
                        "Your suggested target is now {} kcal.",
                        thousands(plan.kcal)
                    ),
                    "Use it",
                    Callback::new(move |()| {
                        app.change(|s| {
                            s.use_plan(plan);
                            Ok(())
                        });
                    }),
                )
            })
            .forget();
        }
    };
    let recent = Memo::new(move |_| {
        app.state.with(|s| {
            s.body()
                .weights
                .into_iter()
                .rev()
                .take(6)
                .collect::<Vec<_>>()
        })
    });
    view! {
        <SheetHead app title="Your weight"/>
        <div class="sheet-body">
            <form class="form gap-1" novalidate on:submit=save>
                <label class="field"><span>"Weight today"</span><span class="with-unit">
                    <input type="text" inputmode="decimal" maxlength="6" autocomplete="off" enterkeyhint="done"
                        prop:value=move || text.get() on:input=move |ev| text.set(event_target_value(&ev))/>
                    <em>{unit.label()}</em></span></label>
                <p class="problem" role="alert">{move || problem.get()}</p>
                <button class="btn">"Save"</button>
            </form>
            <Show when=move || !recent.with(Vec::is_empty)>
                <h2 class="label">"Logged so far"</h2>
                <div class="rows">
                    <For each=move || recent.get() key=Clone::clone let:entry>
                        {
                            let (day, grams) = entry;
                            let label = short_day(&day);
                            let spoken = format!("Remove {label}");
                            view! {
                                <div class="row"><span>{label}</span>
                                    <b class="tnum">{format!("{} {}", body_weight(grams, unit), unit.label())}</b>
                                    <button class="icon" aria-label=spoken on:click=move |_| {
                                        app.change(|s| {
                                            if let Some(body) = &mut s.settings.body { body.weights.remove(&day); }
                                            Ok(())
                                        });
                                    }>{icon("close")}</button></div>
                            }
                        }
                    </For>
                </div>
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn body_weights_keep_their_exact_grams() {
        assert_eq!(body_weight(80_000, Unit::Kg), "80");
        assert_eq!(body_weight(80_460, Unit::Kg), "80.5");
        assert_eq!(body_weight(80_000, Unit::Lb), "176.4");
        // Showing a weight in pounds and saving it again must not move it.
        assert_eq!(read_weight("176.4", Unit::Lb, Some(80_000)), Ok(80_000));
        assert_eq!(read_weight(" 80,5 ", Unit::Kg, None), Ok(80_500));
        assert_eq!(read_weight("200", Unit::Lb, None), Ok(90_718));
        for bad in ["", "abc", "-80", "NaN", "inf", "2", "5000"] {
            assert!(read_weight(bad, Unit::Kg, None).is_err(), "{bad}");
        }
    }

    #[test]
    fn heights_read_in_feet() {
        assert_eq!(feet(1780), (5, 10));
        assert_eq!(feet(1829), (6, 0));
        assert_eq!(feet(1828), (6, 0));
    }
}
