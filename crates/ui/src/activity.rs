//! What the diary adds up to: training, food and weight over a stretch of days,
//! with today's readings from the phone's health app beside them.
use super::*;
use filter::Part;
use plan::body_weight;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Span {
    Week,
    Month,
    Quarter,
}
impl Span {
    fn days(self) -> u64 {
        match self {
            Self::Week => 7,
            Self::Month => 30,
            Self::Quarter => 90,
        }
    }
    /// Days in one bar. Ninety bars would be too thin to read or touch.
    fn step(self) -> u64 {
        if self == Self::Quarter { 7 } else { 1 }
    }
}

#[derive(Clone, Debug, PartialEq)]
struct Bar {
    label: String,
    value: u32,
}
#[derive(Clone, PartialEq)]
struct Report {
    span: Span,
    now: Overview,
    before: Overview,
    streak: u32,
    longest: u32,
    /// Whether there was a workout on each of the last seven days.
    week: [bool; 7],
    period: String,
    sets: Vec<Bar>,
    /// Sets in the same stretches of the days before.
    sets_before: Vec<u32>,
    kcal: Vec<Bar>,
    /// Where the horizontal axis is labelled, from 0 to 1, for bars.
    ticks: Vec<(f64, String)>,
    top: Vec<(Exercise, usize)>,
    kcal_target: Option<u32>,
    protein_target: bool,
    unit: Unit,
    /// Day number from the start of the span, day and grams.
    weights: Vec<(u64, String, u32)>,
    latest: Option<(String, u32)>,
    planned: bool,
}

/// First and last day of every bar, oldest first, all within the span.
fn buckets(today: NaiveDate, span: Span) -> Vec<(NaiveDate, NaiveDate)> {
    let first = today - Days::new(span.days() - 1);
    let step = span.step();
    let mut out = (0..span.days().div_ceil(step))
        .map(|i| {
            let end = today - Days::new(i * step);
            ((end - Days::new(step - 1)).max(first), end)
        })
        .collect::<Vec<_>>();
    out.reverse();
    out
}
fn range(from: NaiveDate, to: NaiveDate) -> String {
    if from.month() == to.month() && from.year() == to.year() {
        format!("{}–{}", from.day(), to.format("%-d %b"))
    } else {
        format!("{} – {}", from.format("%-d %b"), to.format("%-d %b"))
    }
}
fn named(from: NaiveDate, to: NaiveDate, today: NaiveDate) -> String {
    if from != to {
        range(from, to)
    } else if to == today {
        "Today so far".into()
    } else {
        short_day(&to.to_string())
    }
}
/// Weekdays for a week, a date each week for a month, months for a quarter.
fn ticks(bars: &[(NaiveDate, NaiveDate)], span: Span) -> Vec<(f64, String)> {
    let count = bars.len() as f64;
    bars.iter()
        .enumerate()
        .filter_map(|(i, (from, to))| {
            let text = match span {
                Span::Week => to.format("%a").to_string(),
                Span::Month if (bars.len() - 1 - i) % 7 == 3 => to.format("%-d %b").to_string(),
                // The bar that holds the first of a month carries its name.
                Span::Quarter if from.day() == 1 || from.month() != to.month() => {
                    to.format("%b").to_string()
                }
                _ => return None,
            };
            Some(((i as f64 + 0.5) / count, text))
        })
        .collect()
}

fn report(s: &AppState, today: NaiveDate, span: Span) -> Report {
    let first = today - Days::new(span.days() - 1);
    let (from, to) = (first.to_string(), today.to_string());
    let earlier = overview(
        s,
        &(first - Days::new(span.days())).to_string(),
        &(first - Days::new(1)).to_string(),
        &to,
    );
    let now = overview(s, &from, &to, &to);
    let counts = day_counts(s);
    let runs = streak(s, &to);
    let foods = food_days(s, &from, &to);
    let bars = buckets(today, span);
    let logged = |a: NaiveDate, b: NaiveDate| {
        counts
            .range(a.to_string()..=b.to_string())
            .map(|(_, n)| *n as u32)
            .sum()
    };
    let sets = bars
        .iter()
        .map(|&(a, b)| Bar {
            label: named(a, b, today),
            value: logged(a, b),
        })
        .collect();
    let back = Days::new(span.days());
    let sets_before = bars
        .iter()
        .map(|&(a, b)| logged(a - back, b - back))
        .collect();
    let kcal = bars
        .iter()
        .map(|&(a, b)| {
            // A week shows its ordinary day, so a missed day costs nothing.
            let days = foods
                .range(a.to_string()..=b.to_string())
                .filter(|(day, _)| a == b || **day != to)
                .map(|(_, n)| u64::from(n.kcal))
                .collect::<Vec<_>>();
            Bar {
                label: named(a, b, today),
                value: (days.iter().sum::<u64>() / days.len().max(1) as u64) as u32,
            }
        })
        .collect();
    let body = s.body();
    Report {
        span,
        before: earlier,
        streak: runs.current,
        longest: runs.longest,
        week: std::array::from_fn(|i| {
            counts.contains_key(&(today - Days::new(6 - i as u64)).to_string())
        }),
        period: range(first, today),
        sets,
        sets_before,
        kcal,
        ticks: ticks(&bars, span),
        top: now
            .top
            .iter()
            .filter_map(|(id, n)| Some((s.exercise(id)?.clone(), *n)))
            .collect(),
        now,
        kcal_target: s.settings.kcal_target,
        protein_target: s.settings.protein_target_mg.is_some(),
        unit: s.settings.unit,
        weights: body
            .weights
            .range(from..=to.clone())
            .filter_map(|(day, g)| {
                let at = day.parse::<NaiveDate>().ok()? - first;
                Some((at.num_days() as u64, short_day(day), *g))
            })
            .collect(),
        latest: body
            .weights
            .iter()
            .next_back()
            .map(|(day, g)| (short_day(day), *g)),
        planned: body.plan(&to).is_some(),
    }
}

/// The next round number with a round half, for the two lines of the scale.
fn ceiling(max: u32) -> u32 {
    let max = max.max(4);
    let unit = 10u32.pow(max.ilog10());
    [10, 12, 16, 20, 24, 30, 40, 50, 60, 80, 100]
        .into_iter()
        .map(|n| n * unit)
        .filter(|n| n.is_multiple_of(20))
        .map(|n| n / 10)
        .find(|top| *top >= max)
        .unwrap_or(max)
}
fn time(minutes: u32) -> String {
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m}"),
    }
}
fn lifted(grams: u64, unit: Unit) -> String {
    let n = match unit {
        Unit::Kg => grams as f64 / 1000.,
        Unit::Lb => grams as f64 / 453.592_37,
    };
    thousands(n.round() as u32)
}
fn compared(now: usize, before: usize, span: Span) -> Option<String> {
    let change = match (now, before) {
        (_, 0) => return None,
        (a, b) if a == b => "Same as".to_owned(),
        (a, b) if a > b => format!("{} more than", a - b),
        (a, b) => format!("{} fewer than", b - a),
    };
    Some(format!("{change} the {} days before", span.days()))
}

/// A smooth line through every point that never swings past one of them, so
/// the curve cannot show a weight nobody had.
fn curve(points: &[(f64, f64)]) -> String {
    let slope = points
        .windows(2)
        .map(|w| (w[1].1 - w[0].1) / (w[1].0 - w[0].0).max(1e-6))
        .collect::<Vec<_>>();
    let tangent = |i: usize| match (i.checked_sub(1).map(|i| slope[i]), slope.get(i)) {
        (Some(a), Some(&b)) if a * b > 0. => 2. * a * b / (a + b),
        (Some(_), Some(_)) => 0.,
        (Some(a), None) => a,
        (None, Some(&b)) => b,
        (None, None) => 0.,
    };
    let mut path = String::new();
    for (i, (x, y)) in points.iter().enumerate() {
        if i == 0 {
            path = format!("M{x:.1} {y:.1}");
            continue;
        }
        let (px, py) = points[i - 1];
        let third = (x - px) / 3.;
        path += &format!(
            "C{:.1} {:.1} {:.1} {:.1} {x:.1} {y:.1}",
            px + third,
            py + tangent(i - 1) * third,
            x - third,
            y - tangent(i) * third
        );
    }
    path
}

/// What a chart is read by: the position under the finger, if any.
type At = RwSignal<Option<usize>>;

/// The headline of a chart. It turns into whatever is being touched, so there
/// is no bubble to cover the data and nothing else to look at.
fn headline(at: At, rest: (String, String), points: Vec<(String, String)>) -> impl IntoView {
    let points = StoredValue::new(points);
    let rest = StoredValue::new(rest);
    let read = move |pick: fn(&(String, String)) -> &String| {
        at.get()
            .and_then(|i| points.with_value(|p| p.get(i).map(|p| pick(p).clone())))
            .unwrap_or_else(|| rest.with_value(|r| pick(r).clone()))
    };
    view! {
        <div class="headline" aria-hidden="true">
            <b class="num">{move || read(|p| &p.0)}</b><span>{move || read(|p| &p.1)}</span>
        </div>
        <p class="heard">{rest.with_value(|r| format!("{} {}", r.0, r.1))}</p>
    }
}

/// Lines, labels and touch for any chart. Drag, or use the arrow keys.
fn plot(
    title: &'static str,
    at: At,
    points: Vec<(f64, String)>,
    scale: Vec<(f64, String)>,
    ticks: Vec<(f64, String)>,
    marks: impl IntoView,
) -> impl IntoView {
    let count = points.len();
    let points = StoredValue::new(points);
    let find = move |ev: &web_sys::PointerEvent| {
        let width = event_target::<web_sys::Element>(ev).client_width().max(1);
        let x = f64::from(ev.offset_x()) / f64::from(width);
        at.set(points.with_value(|p| {
            let gap = |i: &usize| (p[*i].0 - x).abs();
            (0..p.len()).min_by(|a, b| gap(a).total_cmp(&gap(b)))
        }));
    };
    let text = move || {
        at.get()
            .and_then(|i| points.with_value(|p| p.get(i).map(|p| p.1.clone())))
            .unwrap_or_else(|| title.to_owned())
    };
    view! {
        <div class="plot">
            <div class="field-of" role="slider" tabindex="0" aria-label=title aria-orientation="horizontal"
                aria-valuemin="1" aria-valuemax=count.to_string()
                aria-valuenow=move || (at.get().unwrap_or(count.saturating_sub(1)) + 1).to_string()
                aria-valuetext=text
                on:pointerdown=move |ev| find(&ev) on:pointermove=move |ev| find(&ev)
                on:pointerleave=move |_| at.set(None) on:pointercancel=move |_| at.set(None)
                on:blur=move |_| at.set(None)
                on:keydown=move |ev| {
                    let last = count.saturating_sub(1);
                    let now = at.get_untracked();
                    let next = match ev.key().as_str() {
                        "ArrowLeft" | "ArrowDown" => now.map_or(last, |i| i.saturating_sub(1)),
                        "ArrowRight" | "ArrowUp" => now.map_or(last, |i| (i + 1).min(last)),
                        "Home" => 0,
                        "End" => last,
                        _ => return,
                    };
                    ev.prevent_default();
                    at.set(Some(next));
                }>
                {scale.iter().map(|(y, _)| view! { <hr style=format!("top:{:.1}%", y * 100.)/> }).collect_view()}
                {marks}
            </div>
            <div class="scale" aria-hidden="true">{scale.into_iter().map(|(y, text)| view! {
                <small style=format!("top:{:.1}%", y * 100.)>{text}</small> }).collect_view()}</div>
            <div class="when" aria-hidden="true">{ticks.into_iter().map(|(x, text)| view! {
                <small style=format!("left:{:.2}%", x * 100.)>{text}</small> }).collect_view()}</div>
        </div>
    }
}

/// `strong` picks the bars that made it. Without it all of them are.
fn columns<F: Fn(u32) -> bool>(
    title: &'static str,
    unit: &'static str,
    at: At,
    bars: &[Bar],
    ticks: Vec<(f64, String)>,
    target: Option<u32>,
    strong: F,
) -> impl IntoView + use<F> {
    let fresh = once(true, 1000);
    let most = bars.iter().map(|b| b.value).max().unwrap_or(0);
    let top = ceiling(most.max(target.unwrap_or(0)));
    let share = |v: u32| f64::from(v) / f64::from(top) * 100.;
    let count = bars.len();
    let points = bars
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let amount = if b.value == 0 {
                "nothing logged".into()
            } else {
                format!("{} {unit}", thousands(b.value))
            };
            (
                (i as f64 + 0.5) / count as f64,
                format!("{}: {amount}", b.label),
            )
        })
        .collect();
    let marks = view! {
        <div class="bars" class:fresh=fresh>
            {bars.iter().enumerate().map(|(i, b)| view! {
                <span class:dim=move || at.get().is_some_and(|n| n != i)>
                    <i class:soft=!strong(b.value) style=format!("height:{:.1}%;--late:{}ms", share(b.value), i * 240 / count)></i></span>
            }).collect_view()}
        </div>
        {target.map(|t| view! { <em class="goal" style=format!("bottom:{:.1}%", share(t))></em> })}
    };
    let scale = vec![(0., thousands(top)), (0.5, thousands(top / 2))];
    plot(title, at, points, scale, ticks, marks)
}

fn trend(at: At, r: &Report) -> impl IntoView + use<> {
    let unit = r.unit;
    let one = if unit == Unit::Kg { 1000. } else { 453.592_37 };
    let value = |g: u32| f64::from(g) / one;
    let low = r
        .weights
        .iter()
        .map(|w| value(w.2))
        .fold(f64::MAX, f64::min);
    let high = r.weights.iter().map(|w| value(w.2)).fold(0., f64::max);
    // Whole numbers around the line, never closer than two apart, so a glass
    // of water does not look like news.
    let base = (low - 0.1).floor();
    let mut size = ((high + 0.1).ceil() - base).max(2.);
    if size % 2. != 0. {
        size += 1.;
    }
    let days = r.span.days() as f64;
    // The middle of each day, in line with the bars above.
    let spots = r
        .weights
        .iter()
        .map(|(day, _, g)| ((*day as f64 + 0.5) / days, 1. - (value(*g) - base) / size))
        .collect::<Vec<_>>();
    let scaled = spots
        .iter()
        .map(|(x, y)| (x * 320., y * 100.))
        .collect::<Vec<_>>();
    let line = curve(&scaled);
    let (first, last) = (scaled[0].0, scaled[scaled.len() - 1].0);
    let area = format!("{line}L{last:.1} 100L{first:.1} 100Z");
    let points = r
        .weights
        .iter()
        .zip(&spots)
        .map(|((_, label, g), (x, _))| {
            let g = body_weight(*g, unit);
            (*x, format!("{label}: {g} {}", unit.label()))
        })
        .collect();
    let scale = [0., 0.5, 1.]
        .into_iter()
        .map(|y| (y, format!("{:.0}", base + size * (1. - y))))
        .collect();
    let spots = StoredValue::new(spots);
    let here = move || spots.with_value(|s| s[at.get().unwrap_or(s.len() - 1).min(s.len() - 1)]);
    let marks = view! {
        <svg viewBox="0 0 320 100" preserveAspectRatio="none" aria-hidden="true">
            <defs><linearGradient id="under-weight" x1="0" y1="0" x2="0" y2="1">
                <stop offset="0" stop-color="var(--a3)" stop-opacity=".26"/><stop offset="1" stop-color="var(--a3)" stop-opacity="0"/>
            </linearGradient></defs>
            <path class="under" d=area/><path class="over" d=line/>
        </svg>
        <u hidden=move || at.get().is_none() style=move || format!("left:{:.2}%", here().0 * 100.)></u>
        <b class="dot" style=move || { let (x, y) = here(); format!("left:{:.2}%;top:{:.2}%", x * 100., y * 100.) }></b>
    };
    plot(
        "Weight over time",
        at,
        points,
        scale,
        r.ticks.clone(),
        marks,
    )
}

#[component]
pub(super) fn ActivityTab(app: App) -> impl IntoView {
    let Active(front) = expect_context::<Active>();
    let page = filter::Page::new();
    let span = page.span;
    let shown = RwSignal::new(None::<Report>);
    // Adds up the whole diary, so only while someone is looking.
    Effect::new(move |_| {
        if !front.get() {
            return;
        }
        let Ok(today) = app.date.get().parse::<NaiveDate>() else {
            return;
        };
        let next = Some(app.state.with(|s| report(s, today, span.get())));
        if shown.with_untracked(|old| *old != next) {
            shown.set(next)
        }
    });
    view! {
        <div class="strip" aria-hidden="true"></div>
        <section class="hero sum-up" aria-label="Training">
            <div class="top"><h1>"Activity"</h1><small>{move || shown.with(|r| r.as_ref().map(|r| r.period.clone()))}</small></div>
            {move || shown.with(|r| r.as_ref().map(training))}
        </section>
        <div class="deck">
            {move || page.shows(Part::Highlights).then(|| shown.with(|r| r.as_ref().map(|r| feats(app, r))))}
            <Show when=move || page.shows(Part::Today)><Readings app/></Show>
            {move || shown.with(|r| r.as_ref().map(|r| view! {
                {page.shows(Part::Calories).then(|| eating(app, r))}
                {page.shows(Part::Weight).then(|| weight(app, r))}
                {page.shows(Part::Favourites).then(|| favourites(app, r))}
            }))}
            <button class="link all" on:click=move |_| app.push(Route::Numbers(span.get_untracked().days()))>"See all numbers"</button>
        </div>
        <div class="finder alone">
            {filter::fab("Choose what to show", move || Some(match span.get() { Span::Week => "Week", Span::Month => "Month", Span::Quarter => "3 months" }.into()),
                move || app.push(Route::FilterPage(page)))}
        </div>
    }
}

fn running(values: impl Iterator<Item = u32>) -> Vec<u32> {
    values
        .scan(0, |sum, n| {
            *sum += n;
            Some(*sum)
        })
        .collect()
}

/// Sets added up day by day, over the same line for the days before. Where the
/// two part shows at a glance who is ahead.
fn training(r: &Report) -> impl IntoView + use<> {
    let at = RwSignal::new(None);
    let sets = r.now.sets;
    let word = |n: usize| if n == 1 { "set" } else { "sets" };
    let sum = running(r.sets.iter().map(|b| b.value));
    let past = running(r.sets_before.iter().copied());
    let points = r
        .sets
        .iter()
        .zip(&sum)
        .map(|(b, sum)| {
            (
                thousands(*sum),
                format!("sets · {} (+{})", b.label, b.value),
            )
        })
        .collect();
    let days = quantity(r.now.days_trained, "day");
    let about = if sets == 0 {
        "sets so far".into()
    } else {
        format!("{} on {days}", word(sets))
    };
    let note = if sets == 0 {
        "Log a set on Train to fill this in".into()
    } else {
        compared(sets, r.before.sets, r.span)
            .unwrap_or_else(|| format!("In the last {} days", r.span.days()))
    };
    let compares = r.before.sets > 0;
    view! {
        {headline(at, (thousands(sets as u32), about), points)}
        <p class="note-line">{compares.then(|| view! { <i class="dash" aria-hidden="true"></i> })}{note}</p>
        {climb(at, r, &sum, compares.then_some(past.as_slice()))}
    }
}

fn climb(at: At, r: &Report, sum: &[u32], past: Option<&[u32]>) -> impl IntoView + use<> {
    let fresh = once(true, 1300);
    let most = sum.last().max(past.and_then(<[u32]>::last)).copied();
    let top = ceiling(most.unwrap_or(0));
    let count = sum.len() as f64;
    let spots = |values: &[u32]| {
        values
            .iter()
            .enumerate()
            .map(|(i, v)| {
                (
                    (i as f64 + 0.5) / count,
                    1. - f64::from(*v) / f64::from(top),
                )
            })
            .collect::<Vec<_>>()
    };
    let line = |spots: &[(f64, f64)]| {
        curve(
            &spots
                .iter()
                .map(|(x, y)| (x * 320., y * 100.))
                .collect::<Vec<_>>(),
        )
    };
    let now = spots(sum);
    let path = line(&now);
    let (first, last) = (now[0].0 * 320., now[now.len() - 1].0 * 320.);
    let area = format!("{path}L{last:.1} 100L{first:.1} 100Z");
    let points = r
        .sets
        .iter()
        .zip(&now)
        .zip(sum)
        .map(|((b, (x, _)), sum)| {
            let amount = match b.value {
                0 => "nothing logged".into(),
                n => quantity(n as usize, "set"),
            };
            (
                *x,
                format!("{}: {amount}, {} in total", b.label, thousands(*sum)),
            )
        })
        .collect();
    let now = StoredValue::new(now);
    let here = move || now.with_value(|s| s[at.get().unwrap_or(s.len() - 1).min(s.len() - 1)]);
    let marks = view! {
        <div class="climb" class:fresh=fresh>
            <svg viewBox="0 0 320 100" preserveAspectRatio="none" aria-hidden="true">
                <defs><linearGradient id="under-sets" x1="0" y1="0" x2="0" y2="1">
                    <stop offset="0" stop-color="#fff" stop-opacity=".42"/><stop offset="1" stop-color="#fff" stop-opacity="0"/>
                </linearGradient></defs>
                {past.map(|p| view! { <path class="past" d=line(&spots(p))/> })}
                <path class="rise" d=area/><path class="over" d=path/>
            </svg>
        </div>
        <u hidden=move || at.get().is_none() style=move || format!("left:{:.2}%", here().0 * 100.)></u>
        <b class="dot" class:fresh=fresh style=move || { let (x, y) = here(); format!("left:{:.2}%;top:{:.2}%", x * 100., y * 100.) }></b>
    };
    let scale = vec![(0., thousands(top)), (0.5, thousands(top / 2))];
    plot("Sets over time", at, points, scale, r.ticks.clone(), marks)
}

/// A reading of today: a small drawing, the number, and what it counts.
fn gauge(art: impl IntoView, value: String, label: String) -> impl IntoView {
    view! {
        <span class="art-of" aria-hidden="true">{art}</span>
        <b class="num">{value}</b>
        <small>{label}</small>
    }
}

/// One of the four numbers that carry the page. It counts up when it is first
/// seen. `change` sets it against the days before.
fn feat(
    art: impl IntoView,
    value: f64,
    show: impl Fn(f64) -> String + Send + Sync + 'static,
    label: &'static str,
    change: Option<String>,
) -> impl IntoView {
    let shown = rolling(0., move || value);
    view! {
        <span class="art-of" aria-hidden="true">{art}</span>
        <b class="num">{move || show(shown.get())}</b>
        <small>{label}{change.map(|c| view! { " "<em>{c}</em> })}</small>
    }
}

/// How much more or less than before, where that is worth a word.
fn change(now: u64, before: u64) -> Option<String> {
    if before == 0 || now == before {
        return None;
    }
    let share = now.abs_diff(before) * 100 / before;
    let sign = if now > before { "+" } else { "−" };
    // A few percent are noise. Several times as much says more about a slow start than about now.
    (5..=300)
        .contains(&share)
        .then(|| format!("{sign}{share}%"))
}

/// An ordinary workout as part of an hour.
fn dial(minutes: u32, workouts: usize) -> impl IntoView {
    const ROUND: f64 = 50.27;
    let share = f64::from(minutes) / workouts.max(1) as f64 / 60.;
    // A thick stroke around half the radius fills the whole disc.
    let filled = ROUND * share.clamp(0.04, 1.);
    view! {
        <svg class="dial-of" viewBox="0 0 34 34"><circle cx="17" cy="17" r="16"/>
            <circle class="done" cx="17" cy="17" r="8" stroke-dasharray=format!("{filled:.1} {ROUND}")/></svg>
    }
}

/// Plates on a bar, one more for each step in what an ordinary day moves.
fn plates(grams: u64, days: usize) -> impl IntoView {
    let each = grams / days.max(1) as u64 / 1000;
    let on = 1 + [500, 1500, 3000, 6000]
        .iter()
        .filter(|kg| each >= **kg)
        .count();
    view! {
        <svg viewBox="0 0 48 34"><rect x="0" y="15" width="48" height="4" rx="2"/>
            {[34., 34., 28., 22., 16.].into_iter().enumerate().map(|(i, tall)| view! {
                <rect class:done=i < on x=(4 + i * 8).to_string() y=format!("{:.0}", 17. - tall / 2.) width="6" height=tall.to_string() rx="2.5"/>
            }).collect_view()}</svg>
    }
}

/// A staircase that lights up a step for every best.
fn stairs(bests: usize) -> impl IntoView {
    view! {
        <svg viewBox="0 0 44 34">{(0..5).map(|i| {
            let tall = 8. + 6.5 * i as f64;
            view! { <rect class:done=i < bests x=(i * 9).to_string() y=format!("{:.1}", 34. - tall) width="7" height=tall.to_string() rx="2.5"/> }
        }).collect_view()}</svg>
    }
}

/// The last seven days as squares of the workout graph, today in the ring.
fn week(days: [bool; 7]) -> impl IntoView {
    view! {
        <svg viewBox="0 0 46 34">{days.into_iter().enumerate().map(|(i, on)| {
            // Four above, three below. The gap at the end is still to come.
            let (x, y) = (i % 4 * 12, 5 + i / 4 * 13);
            view! { <rect class:done=on class:today=i == 6 x=x.to_string() y=y.to_string() width="10" height="10" rx="3"/> }
        }).collect_view()}</svg>
    }
}

/// Long numbers would push their neighbours aside.
fn short(value: String) -> String {
    match value.replace(',', "").parse::<u64>() {
        Ok(n) if n >= 1_000_000 => format!("{:.1}m", n as f64 / 1e6),
        Ok(n) if n >= 100_000 => format!("{}k", n / 1000),
        _ => value,
    }
}

/// Four across, or two by two when the text is large. Never three and one.
fn pairs<T: IntoView + 'static>(cells: Vec<T>) -> impl IntoView {
    let mut cells = cells.into_iter();
    let mut rows = vec![];
    while let Some(first) = cells.next() {
        rows.push(view! { <div class="two">{first}{cells.next()}</div> });
    }
    rows
}

fn feats(app: App, r: &Report) -> impl IntoView + use<> {
    let (o, was) = (&r.now, &r.before);
    let unit = r.unit;
    let more = match (o.bests, was.bests) {
        (a, b) if b > 0 && a > b => Some(format!("+{}", a - b)),
        (a, b) if b > a => Some(format!("−{}", b - a)),
        _ => None,
    };
    let longest = (r.longest > r.streak).then(|| format!("best {}", r.longest));
    let trained = feat(
        dial(o.minutes, o.days_trained),
        f64::from(o.minutes),
        |v| time(v.round() as u32),
        "training",
        change(o.minutes.into(), was.minutes.into()),
    );
    // The weight leads. Without any, the time does.
    let (lead, second) = if o.lifted_g > 0 {
        let lifted = feat(
            plates(o.lifted_g, o.days_trained),
            o.lifted_g as f64 / 1000.,
            move |v| short(lifted((v * 1000.) as u64, unit)),
            if unit == Unit::Kg {
                "kg lifted"
            } else {
                "lb lifted"
            },
            change(o.lifted_g, was.lifted_g),
        );
        (lifted.into_any(), Some(view! { <div>{trained}</div> }))
    } else {
        (trained.into_any(), None)
    };
    let bests = if o.bests == 1 {
        "new best"
    } else {
        "new bests"
    };
    let steps = feat(
        stairs(o.bests),
        o.bests as f64,
        |v| format!("{v:.0}"),
        bests,
        more,
    );
    let run = feat(
        week(r.week),
        f64::from(r.streak),
        |v| format!("{v:.0}"),
        "day streak",
        longest,
    );
    // Four zeros say nothing.
    (o.sets > 0 || r.streak > 0).then(|| view! {
        <section class="feats" aria-label="Highlights">
            <div class="lead">{lead}</div>
            <div class="trio">
                {second}
                <div>{steps}</div>
                <button aria-label=format!("{} day streak", r.streak) on:click=move |_| app.push(Route::Streak)>{run}</button>
            </div>
        </section>
    })
}

/// Where the energy came from. Lengths follow calories, labels say grams.
fn split(n: Nutrition) -> impl IntoView {
    let parts = [
        ("Protein", n.protein_mg, 4, "p"),
        ("Carbs", n.carbs_mg, 4, "c"),
        ("Fat", n.fat_mg, 9, "f"),
    ];
    view! {
        <div class="split">
            <div aria-hidden="true">{parts.iter().filter(|p| p.1 > 0).map(|p| view! {
                <i class=p.3 style=format!("flex-grow:{}", u64::from(p.1) * p.2)></i> }).collect_view()}</div>
            <ul>{parts.iter().map(|p| view! {
                <li><i class=p.3 aria-hidden="true"></i><small>{p.0}</small><b class="tnum">{format!("{} g", grams(p.1))}</b></li> }).collect_view()}</ul>
        </div>
    }
}

fn eating(app: App, r: &Report) -> impl IntoView + use<> {
    let at = RwSignal::new(None);
    let o = &r.now;
    let any = r.kcal.iter().any(|b| b.value > 0);
    let complete = o.food_days > 0;
    let title = if r.span.step() == 1 {
        "Calories per day"
    } else {
        "Calories on an average day"
    };
    let points = r
        .kcal
        .iter()
        .map(|b| (thousands(b.value), format!("kcal · {}", b.label)))
        .collect();
    let target = r.kcal_target;
    let near = move |v: u32| target.is_none_or(|t| u64::from(v.abs_diff(t)) * 10 <= u64::from(t));
    let rest = if complete {
        (thousands(o.average.kcal), "kcal on an average day".into())
    } else {
        (
            "–".to_owned(),
            "Averages start once a day is complete".into(),
        )
    };
    let reached = match (o.protein_days, o.food_days) {
        (n, all) if n == all => "Protein target reached every day.".to_owned(),
        (n, all) => format!("Protein target reached on {n} of {}.", quantity(all, "day")),
    };
    view! {
        <section class="part" aria-label="Food"><h2>"Calories"</h2>
            {if any {
                view! {
                    {headline(at, rest, points)}
                    {columns(title, "kcal", at, &r.kcal, r.ticks.clone(), target, near)}
                    {target.map(|t| view! { <p class="keys"><span><i class="solid" aria-hidden="true"></i>{format!("Close to {} on {} of {}", thousands(t), o.kcal_days, quantity(o.food_days, "day"))}</span></p> })}
                    {complete.then(|| split(o.average))}
                    {(complete && r.protein_target).then(|| view! { <p class="quiet">{reached}</p> })}
                }.into_any()
            } else {
                view! { <p class="quiet">"Add a meal under Food and your days line up here."</p> }.into_any()
            }}
            {(!r.planned).then(|| view! { <button class="mini" on:click=move |_| app.push(Route::Plan { welcome: false })>"Set my targets"</button> })}
        </section>
    }
}

fn weight(app: App, r: &Report) -> impl IntoView + use<> {
    let at = RwSignal::new(None);
    let unit = r.unit;
    let days = r.span.days();
    let change = match (r.weights.first(), r.weights.last()) {
        (Some(a), Some(b)) if r.weights.len() > 1 => {
            let gap = body_weight(a.2.abs_diff(b.2), unit);
            Some(match gap.as_str() {
                "0" => format!("steady over {days} days"),
                _ if b.2 > a.2 => format!("up {gap} in {days} days"),
                _ => format!("down {gap} in {days} days"),
            })
        }
        _ => None,
    };
    let points = r
        .weights
        .iter()
        .map(|(_, day, g)| (body_weight(*g, unit), format!("{} · {day}", unit.label())))
        .collect();
    view! {
        <section class="part" aria-label="Weight">
            <div class="part-head"><h2>"Weight"</h2>
                <button class="mini" aria-label="Log weight" on:click=move |_| app.push(Route::Weigh)>{icon("plus")}"Log"</button></div>
            {match r.latest.clone() {
                None => view! { <p class="quiet">"Log it now and then to see where it’s heading."</p> }.into_any(),
                Some((day, g)) => {
                    let about = change.unwrap_or(day);
                    view! {
                        {headline(at, (body_weight(g, unit), format!("{} · {about}", unit.label())), points)}
                        {(r.weights.len() > 1).then(|| trend(at, r))}
                    }.into_any()
                }
            }}
        </section>
    }
}

fn favourites(app: App, r: &Report) -> impl IntoView + use<> {
    let most = r.top.first().map_or(1, |t| t.1);
    (!r.top.is_empty()).then(|| {
        view! {
            <section class="part" aria-label="Most trained"><h2>"Most trained"</h2>
                {r.top.iter().map(|(x, n)| {
                    let id = x.id.clone();
                    let motion = app.state.with_untracked(|s| exercises::movement(s, x));
                    view! {
                        <button class="row move rank" on:click=move |_| app.push(Route::Detail(id.clone()))>
                            <span class="thumb" aria-hidden="true">{exercises::thumb(motion)}</span>
                            <span><strong>{x.name.clone()}</strong>
                                <i class="reach" aria-hidden="true"><i style=format!("width:{}%", n * 100 / most)></i></i></span>
                            <span class="end tnum">{quantity(*n, "set")}</span></button>
                    }
                }).collect_view()}
            </section>
        }
    })
}

/// Every day as text, for reading closely or without the charts.
#[component]
pub(super) fn Numbers(app: App, days: u64) -> impl IntoView {
    let rows = app.state.with_untracked(|s| {
        let today = app.date.get_untracked();
        let from = today
            .parse::<NaiveDate>()
            .map(|d| (d - Days::new(days.max(1) - 1)).to_string())
            .unwrap_or_default();
        let (sets, foods, body) = (day_counts(s), food_days(s, &from, &today), s.body());
        let unit = s.settings.unit;
        let mut all = std::collections::BTreeSet::new();
        all.extend(sets.range(from.clone()..=today.clone()).map(|d| d.0));
        all.extend(foods.keys());
        all.extend(body.weights.range(from..=today.clone()).map(|d| d.0));
        all.into_iter()
            .rev()
            .map(|day| {
                let dash = || "–".to_owned();
                [
                    short_day(day),
                    sets.get(day).map_or_else(dash, usize::to_string),
                    foods.get(day).map_or_else(dash, |n| thousands(n.kcal)),
                    foods
                        .get(day)
                        .map_or_else(dash, |n| ((n.protein_mg + 500) / 1000).to_string()),
                    body.weights
                        .get(day)
                        .map_or_else(dash, |g| body_weight(*g, unit)),
                ]
            })
            .collect::<Vec<_>>()
    });
    let unit = app.state.with_untracked(|s| s.settings.unit.label());
    view! {
        <SheetHead app title=format!("Last {days} days")/>
        <div class="sheet-body">
            {if rows.is_empty() {
                view! { <p class="quiet">"Nothing logged in these days."</p> }.into_any()
            } else {
                view! {
                    <table class="numbers"><thead><tr>
                        <th scope="col">"Day"</th><th scope="col">"Sets"</th><th scope="col">"kcal"</th><th scope="col">"Protein"</th><th scope="col">{unit}</th></tr></thead>
                        <tbody>{rows.into_iter().map(|[day, rest @ ..]| view! {
                            <tr><th scope="row">{day}</th>{rest.into_iter().map(|v| view! { <td>{v}</td> }).collect_view()}</tr> }).collect_view()}</tbody>
                    </table>
                }.into_any()
            }}
        </div>
    }
}

/// How far today is towards an ordinary day, around what is being counted.
fn ring(share: Option<f64>, art: &'static str) -> impl IntoView {
    const ROUND: f64 = 97.39;
    view! {
        <span class="ring">
            <svg viewBox="0 0 36 36"><circle cx="18" cy="18" r="15.5"/>
                {share.map(|share| {
                    let gap = ROUND * (1. - share.clamp(0.02, 1.));
                    view! { <circle class="done" cx="18" cy="18" r="15.5" stroke-dasharray=ROUND.to_string() stroke-dashoffset=format!("{gap:.1}")/> }
                })}</svg>
            {icon(art)}
        </span>
    }
}

/// Read when the tab opens and shown as they are. Never kept or sent.
#[component]
fn Readings(app: App) -> impl IntoView {
    let Active(front) = expect_context::<Active>();
    let phone = Memo::new(move |_| {
        app.info.with(|i| match i["platform"].as_str() {
            Some("ios") => Some("Apple Health"),
            Some("android") => Some("Health Connect"),
            _ => None,
        })
    });
    let on = Memo::new(move |_| app.state.with(|s| s.settings.health_enabled));
    let data = RwSignal::new(None::<(Value, Value)>);
    Effect::new(move |_| {
        if !front.get() || phone.get().is_none() || !on.get() {
            return;
        }
        let Some(midnight) = app
            .date
            .get()
            .parse::<NaiveDate>()
            .ok()
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .map(|t| t.and_utc().timestamp_millis() - i64::from(offset()) * 60_000)
        else {
            return;
        };
        spawn_local(async move {
            let read = |start: i64, end: i64| async move {
                plugin("health_read", json!({"startMs":start,"endMs":end}))
                    .await
                    .unwrap_or_default()
            };
            let today = read(midnight, now().max(midnight + 1)).await;
            let week = read(midnight - 7 * 86_400_000, midnight).await;
            data.try_set(Some((today, week)));
        });
    });
    let cells = move || {
        let (today, week) = data.get()?;
        let cells = [
            ("steps", "steps", "moves", true),
            ("activeCalories", "kcal burned", "bolt", true),
            ("workoutMinutes", "min active", "clock", true),
            ("restingHeartRate", "bpm at rest", "heart", false),
        ]
        .into_iter()
        .filter_map(|(key, label, art, sum)| {
            let usual = week[key]
                .as_f64()
                .map(|v| if sum { v / 7. } else { v })
                .filter(|v| *v >= 1.);
            let value = today[key].as_f64();
            (value.is_some() || usual.is_some()).then(|| {
                let show = |v: f64| thousands(v.max(0.).round() as u32);
                let share = usual.filter(|_| sum).map(|u| value.unwrap_or(0.) / u);
                view! {
                    <div>
                        {gauge(ring(share, art), value.map_or_else(|| "–".into(), |v| short(show(v))), label.into())}
                        {usual.map(|u| view! { <small class="usual">{format!("{} {}", if sum { "of" } else { "usually" }, short(show(u)))}</small> })}
                    </div>
                }
            })
        })
        .collect::<Vec<_>>();
        Some(cells)
    };
    view! {
        {move || phone.get().map(|service| if !on.get() {
            view! { <button class="invite" on:click=move |_| app.push(Route::Health)>
                {icon("heart")}<span><strong>"Add steps and heart rate"</strong><small>{format!("From {service}. They stay on your phone.")}</small></span>{icon("next")}</button> }.into_any()
        } else {
            view! {
                <section class="part" aria-label="Today"><h2>"Today"</h2>
                    {move || match cells() {
                        None => view! { <p class="quiet" role="status">"Looking for readings…"</p> }.into_any(),
                        Some(cells) if cells.is_empty() => view! { <p class="quiet">{format!("{service} has no readings to show yet.")}</p> }.into_any(),
                        Some(cells) => view! { <div class="gauges">{pairs(cells)}</div> }.into_any(),
                    }}
                </section>
            }.into_any()
        })}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bars_cover_each_day_once() {
        let today = "2026-03-01".parse::<NaiveDate>().unwrap();
        for (span, count) in [(Span::Week, 7), (Span::Month, 30), (Span::Quarter, 13)] {
            let bars = buckets(today, span);
            assert_eq!(bars.len(), count);
            assert_eq!(bars.last().unwrap().1, today);
            assert_eq!(bars[0].0, today - Days::new(span.days() - 1));
            assert!(bars.iter().all(|(a, b)| a <= b));
            assert!(bars.windows(2).all(|w| w[0].1 + Days::new(1) == w[1].0));
        }
    }

    #[test]
    fn scales_end_and_halve_on_round_numbers() {
        assert_eq!(
            [0, 7, 11, 23, 95, 2_200, 3_100].map(ceiling),
            [4, 8, 12, 24, 100, 2_400, 4_000]
        );
        for n in 1..12_000 {
            let top = ceiling(n);
            assert!(
                top >= n && top <= 2 * n.max(4) && top.is_multiple_of(2),
                "{n}"
            );
        }
    }

    #[test]
    fn axes_name_the_right_bars() {
        let today = "2026-12-29".parse::<NaiveDate>().unwrap();
        let names = |span| {
            ticks(&buckets(today, span), span)
                .into_iter()
                .map(|t| t.1)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            names(Span::Week),
            ["Wed", "Thu", "Fri", "Sat", "Sun", "Mon", "Tue"]
        );
        assert_eq!(names(Span::Month), ["5 Dec", "12 Dec", "19 Dec", "26 Dec"]);
        assert_eq!(names(Span::Quarter), ["Oct", "Nov", "Dec"]);
    }

    #[test]
    fn a_curve_stays_between_its_points() {
        let path = curve(&[(0., 10.), (10., 90.), (20., 90.), (30., 20.)]);
        // Control points between two equal values stay on their level.
        assert!(path.contains("13.3 90.0 16.7 90.0 20.0 90.0"), "{path}");
        assert!(!path.contains("NaN"));
        assert_eq!(curve(&[(5., 5.)]), "M5.0 5.0");
    }

    #[test]
    fn comparisons_read_naturally() {
        let text = |a, b| compared(a, b, Span::Week).unwrap_or_default();
        assert_eq!(text(5, 0), "");
        assert_eq!(text(5, 4), "1 more than the 7 days before");
        assert_eq!(text(4, 9), "5 fewer than the 7 days before");
        assert_eq!(text(4, 4), "Same as the 7 days before");
        assert_eq!(change(112, 100).as_deref(), Some("+12%"));
        assert_eq!(change(50, 100).as_deref(), Some("−50%"));
        assert_eq!(
            [(5, 0), (5, 5), (99, 100), (1000, 100)].map(|(a, b)| change(a, b)),
            [const { None }; 4]
        );
        assert_eq!(running([3, 0, 4].into_iter()), [3, 3, 7]);
        assert_eq!([0, 60, 95].map(time), ["0 min", "1 h", "1 h 35"]);
        assert_eq!(lifted(1_234_567, Unit::Kg), "1,235");
        let long = |s: &str| short(s.to_owned());
        assert_eq!(
            ["99,999", "245,900", "1,250,000", "3 h 22"].map(long),
            ["99,999", "245k", "1.2m", "3 h 22"]
        );
    }
}
