//! Shared controls. Screens compose these instead of styling their own.
use super::*;

/// Single-stroke icons on a 24 grid, drawn for this app.
pub(crate) fn icon(name: &'static str) -> impl IntoView {
    let path = match name {
        "back" => "M15 5l-7 7 7 7",
        "next" => "M9 5l7 7-7 7",
        "close" => "M6 6l12 12M18 6L6 18",
        "down" => "M5 9l7 7 7-7",
        "plus" => "M12 5v14M5 12h14",
        "minus" => "M5 12h14",
        "up" => "M12 19V5M6 11l6-6 6 6",
        "search" => "M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13ZM15.5 15.5L20 20",
        "camera" => {
            "M4 8.5h3.2L9 6h6l1.8 2.5H20a1 1 0 0 1 1 1V18a1 1 0 0 1-1 1H4a1 1 0 0 1-1-1V9.5a1 1 0 0 1 1-1ZM12 16.4a3.1 3.1 0 1 0 0-6.2 3.1 3.1 0 0 0 0 6.2Z"
        }
        "photo" => {
            "M5.5 5h13a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2ZM9 10.7a1.2 1.2 0 1 0 0-2.4 1.2 1.2 0 0 0 0 2.4ZM4 16.8l4.8-4.8a1.4 1.4 0 0 1 2 0l2.7 2.7 1.8-1.8a1.4 1.4 0 0 1 2 0L20.3 16"
        }
        "pin" => {
            "M12 21s-6.5-5.7-6.5-11.1a6.5 6.5 0 0 1 13 0C18.5 15.3 12 21 12 21ZM12 12.2a2.3 2.3 0 1 0 0-4.6 2.3 2.3 0 0 0 0 4.6Z"
        }
        "check" => "M5 12.5l4.5 4.5L19 7.5",
        "train" => "M4 9.5v5M7.2 7v10M16.8 7v10M20 9.5v5M7.2 12h9.6",
        "food" => {
            "M6 3.5v5.2a2.6 2.6 0 0 0 5.2 0V3.5M8.6 11.3v9.2M17.6 20.5v-7h-2.8V8c0-2.6 1.2-4.3 2.8-4.5Z"
        }
        "filter" => "M4 7h16M7.5 12h9M10.5 17h3",
        "calendar" => {
            "M5.5 6h13a1.5 1.5 0 0 1 1.5 1.5v11a1.5 1.5 0 0 1-1.5 1.5h-13A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6ZM4 10.5h16M8.5 3.8v3.7M15.5 3.8v3.7"
        }
        "copy" => {
            "M10 8.5h8a1.5 1.5 0 0 1 1.5 1.5v8.5A1.5 1.5 0 0 1 18 20h-8a1.5 1.5 0 0 1-1.5-1.5V10A1.5 1.5 0 0 1 10 8.5ZM5.8 15.5A1.3 1.3 0 0 1 4.5 14.2V5.5A1.5 1.5 0 0 1 6 4h8.200a1.3 1.3 0 0 1 1.3 1.3"
        }
        "edit" => "M5 19l.9-3.900L16 5a2.100 2.100 0 0 1 3 3L8.900 18.100ZM14 7l3 3",
        "clock" => "M12 20.5a8.5 8.5 0 1 0 0-17 8.5 8.5 0 0 0 0 17ZM12 7.5V12l3 2",
        "star" => "M12 3.8l2.5 5.2 5.7.8-4.1 4 1 5.7-5.1-2.7-5.1 2.7 1-5.7-4.1-4 5.7-.8Z",
        "flame" => {
            "M12.2 3.5c.4 3.300 5.300 5.2 5.300 10.400a5.5 5.5 0 0 1-11 0c0-1.900.9-3.300 2-4.400.2 1.5.9 2.2 1.8 2.5-.4-3 .1-6.300 1.900-8.5Z"
        }
        "bolt" => "M13.5 3.5L5.5 13.7h5.7l-1 6.8 8.300-10.300h-5.8Z",
        "heart" => {
            "M12 20S4 15.2 4 9.600A4.300 4.300 0 0 1 12 7.400a4.300 4.300 0 0 1 8 2.2C20 15.2 12 20 12 20Z"
        }
        "activity" => "M5.5 20v-6.5M12 20V4M18.5 20V9.5",
        "moves" => {
            "M13.4 6.4a1.9 1.9 0 1 0 0-3.8 1.9 1.9 0 0 0 0 3.8ZM5 11.2l4.3-2.6 3.6 1.2 1.6 3.4 3.6.9M12.9 9.8l-2.3 4.8 3.3 2.7-.6 4.1M10.6 14.6L6.6 20"
        }
        "you" => {
            "M12 11.4a3.9 3.9 0 1 0 0-7.8 3.9 3.9 0 0 0 0 7.8ZM4.6 20.4c.6-3.8 3.6-6 7.4-6s6.8 2.2 7.4 6"
        }
        _ => "",
    };
    view! { <svg class="i" viewBox="0 0 24 24" aria-hidden="true"><path d=path /></svg> }
}

/// Title bar for pushed screens. `children` is the optional right-hand action.
#[component]
pub(crate) fn Bar(
    app: App,
    #[prop(into, optional)] title: String,
    #[prop(optional)] children: Option<Children>,
) -> impl IntoView {
    view! {
        <header class="bar">
            <button class="icon" aria-label="Back" on:click=move |_| app.back()>{icon("back")}</button>
            <strong>{title}</strong>
            <span>{children.map(|c| c())}</span>
        </header>
    }
}

/// A screen body: scrolls on its own and keeps to the reading column.
#[component]
pub(crate) fn Screen(
    app: App,
    #[prop(into, optional)] title: String,
    children: Children,
) -> impl IntoView {
    view! {
        <div class="screen" tabindex="-1"><div class="col">
            <Bar app title/>
            {children()}
            <div style="height:var(--foot);flex:none"></div>
        </div></div>
    }
}

#[derive(Clone)]
pub(crate) struct SheetTitle(pub String);

#[component]
pub(crate) fn SheetHead(app: App, #[prop(into)] title: String) -> impl IntoView {
    let SheetTitle(id) = expect_context();
    view! {
        <header class="sheet-head"><div>
            <h1 id=id>{title}</h1>
            <button class="icon" aria-label="Close" on:click=move |_| app.back()>{icon("close")}</button>
        </div></header>
    }
}

/// Something that unfolds in place and folds away again. While folded it stays
/// on the page, out of reach of taps, the keyboard and screen readers from the
/// first frame, however long it takes to close.
#[component]
pub(crate) fn Reveal(
    #[prop(into)] open: Signal<bool>,
    /// Moves the focus on if the keyboard is inside when this folds. A tap
    /// needs no such place, and focusing a field would open the keyboard.
    #[prop(into, optional)]
    after: Option<Callback<()>>,
    children: Children,
) -> impl IntoView {
    let whole = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        if open.get() {
            return;
        }
        let inside = document().active_element().is_some_and(|el| {
            whole.get_untracked().is_some_and(|w| w.contains(Some(&el)))
                && el.matches(":focus-visible").unwrap_or(false)
        });
        if let Some(after) = after.filter(|_| inside) {
            // What takes over may only be unfolding now.
            request_animation_frame(move || {
                after.try_run(());
            });
        }
    });
    view! {
        <div node_ref=whole class="reveal" class:open=move || open.get() inert=move || !open.get()
            aria-hidden=move || (!open.get()).to_string()>
            <div>{children()}</div>
        </div>
    }
}

/// Pick one of a few. Labels stay visible, so there is nothing to open.
pub(crate) fn segments<T: Copy + PartialEq + Send + Sync + 'static>(
    label: &'static str,
    options: Vec<(T, String)>,
    value: impl Fn() -> T + Copy + Send + Sync + 'static,
    set: impl Fn(T) + Copy + Send + Sync + 'static,
) -> impl IntoView {
    let of = options.len().to_string();
    let keys = options
        .iter()
        .map(|(option, _)| *option)
        .collect::<Vec<_>>();
    // An older backup can hold a value that is no longer offered.
    let at = Memo::new(move |_| keys.iter().position(|key| *key == value()));
    view! {
        <div class="seg" role="group" aria-label=label class:none=move || at.get().is_none()
            style=("--of", of) style=("--at", move || at.get().unwrap_or(0).to_string())>
            {options.into_iter().map(|(option, text)| view! {
                <button type="button" aria-pressed=move || (value() == option).to_string()
                    on:click=move |_| set(option)>{text}</button>
            }).collect_view()}
        </div>
    }
}

pub(crate) fn switch(
    app: App,
    label: &'static str,
    read: fn(&Settings) -> bool,
    write: fn(&mut Settings, bool),
) -> impl IntoView {
    view! {
        <button class="row" role="switch"
            aria-checked=move || app.state.with(|s| read(&s.settings)).to_string()
            on:click=move |_| { app.preferences(|s| write(s, !read(s))); app.tap("tap") }>
            <span>{label}</span><i class="toggle" aria-hidden="true"></i>
        </button>
    }
}

pub(crate) fn link_row(
    app: App,
    label: impl Into<String>,
    end: impl IntoView + 'static,
    route: Route,
) -> impl IntoView {
    let label = label.into();
    view! {
        <button class="row" on:click=move |_| app.push(route.clone())>
            <span>{label}</span><span class="end">{end}</span>{icon("next")}
        </button>
    }
}

pub(crate) fn grams(mg: u32) -> String {
    let tenths = (mg as u64 + 50) / 100;
    if tenths >= 100 || tenths.is_multiple_of(10) {
        format!("{}", (tenths + 5) / 10)
    } else {
        format!("{}.{}", tenths / 10, tenths % 10)
    }
}
pub(crate) fn thousands(n: u32) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',')
        }
        out.push(c)
    }
    out
}
pub(crate) fn short_day(day: &str) -> String {
    day.parse::<NaiveDate>()
        .map(|d| d.format("%a, %-d %b").to_string())
        .unwrap_or_default()
}
pub(crate) fn duration(seconds: u32) -> String {
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
pub(crate) fn quantity(n: usize, singular: &str) -> String {
    format!("{n} {singular}{}", if n == 1 { "" } else { "s" })
}
pub(crate) fn set_text(set: &SetEntry, x: &Exercise, u: Unit) -> String {
    let reps = if x.measure == Measure::Seconds {
        format!("{} sec", set.reps)
    } else {
        quantity(set.reps as usize, "rep")
    };
    if set.weight_g == 0 {
        reps
    } else {
        format!("{} {} × {reps}", u.display(set.weight_g), u.label())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn amounts_read_naturally() {
        assert_eq!(
            [0, 400, 2_449, 9_960, 24_400].map(grams),
            ["0", "0.4", "2.4", "10", "24"]
        );
        assert_eq!(
            [0, 999, 1_248, 1_000_000].map(thousands),
            ["0", "999", "1,248", "1,000,000"]
        );
    }
}
