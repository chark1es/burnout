//! Choices about what a list or a page shows, within reach of a thumb: a round
//! button above the dock opens them as a sheet. They last until the app closes.
use super::*;

/// The library's short descriptions, grouped the way people ask for them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Area {
    Legs,
    Back,
    Chest,
    Shoulders,
    Arms,
    Core,
}
impl Area {
    const ALL: [Self; 6] = [
        Self::Legs,
        Self::Back,
        Self::Chest,
        Self::Shoulders,
        Self::Arms,
        Self::Core,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Legs => "Legs",
            Self::Back => "Back",
            Self::Chest => "Chest",
            Self::Shoulders => "Shoulders",
            Self::Arms => "Arms",
            Self::Core => "Core",
        }
    }
    fn covers(self, muscles: &str) -> bool {
        let text = muscles.to_lowercase();
        // The back of the thighs is not the back.
        let leg = ["leg", "thigh", "hip", "cal"]
            .iter()
            .any(|w| text.contains(w));
        match self {
            Self::Legs => leg,
            Self::Back => text.contains("back") && !text.contains("thigh"),
            _ => text.contains(&self.name().to_lowercase()),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Moves {
    kinds: RwSignal<Vec<Kind>>,
    areas: RwSignal<Vec<Area>>,
}
impl Moves {
    pub(crate) fn new() -> Self {
        Self {
            kinds: RwSignal::new(vec![]),
            areas: RwSignal::new(vec![]),
        }
    }
    pub(crate) fn fits(self, x: &Exercise) -> bool {
        self.kinds.with(|k| k.is_empty() || k.contains(&x.kind))
            && self
                .areas
                .with(|a| a.is_empty() || a.iter().any(|a| a.covers(&x.muscles)))
    }
    pub(crate) fn count(self) -> usize {
        self.kinds.with(Vec::len) + self.areas.with(Vec::len)
    }
    pub(crate) fn clear(self) {
        self.kinds.set(vec![]);
        self.areas.set(vec![]);
    }
}

/// The parts of Activity that can be put away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Part {
    Highlights,
    Today,
    Calories,
    Weight,
    Favourites,
}
#[derive(Clone, Copy, PartialEq)]
pub(crate) struct Page {
    pub span: RwSignal<activity::Span>,
    hidden: RwSignal<Vec<Part>>,
}
impl Page {
    pub(crate) fn new() -> Self {
        Self {
            span: RwSignal::new(activity::Span::Month),
            hidden: RwSignal::new(vec![]),
        }
    }
    pub(crate) fn shows(self, part: Part) -> bool {
        self.hidden.with(|h| !h.contains(&part))
    }
}

/// `label` turns the round button into a wider one that says what is chosen.
pub(crate) fn fab(
    name: &'static str,
    label: impl Fn() -> Option<String> + Copy + Send + Sync + 'static,
    open: impl Fn() + 'static,
) -> impl IntoView {
    view! {
        <button type="button" class="fab" class:wide=move || label().is_some()
            aria-label=move || label().map_or_else(|| name.to_owned(), |l| format!("{name}, {l}")) on:click=move |_| open()>
            {icon("filter")}{move || label().map(|l| view! { <span>{l}</span> })}</button>
    }
}

fn picks<T: Copy + PartialEq + Send + Sync + 'static>(
    app: App,
    label: &'static str,
    options: Vec<(T, &'static str)>,
    on: impl Fn(T) -> bool + Copy + Send + Sync + 'static,
    flip: impl Fn(T) + Copy + 'static,
) -> impl IntoView {
    view! {
        <h2 class="label">{label}</h2>
        <div class="picks" role="group" aria-label=label>
            {options.into_iter().map(|(option, name)| view! {
                <button type="button" aria-pressed=move || on(option).to_string()
                    on:click=move |_| { flip(option); app.tap("tap") }>{name}</button>
            }).collect_view()}
        </div>
    }
}
fn toggle<T: Copy + PartialEq + Send + Sync + 'static>(list: RwSignal<Vec<T>>, item: T) {
    list.update(|l| {
        if l.contains(&item) {
            l.retain(|i| *i != item)
        } else {
            l.push(item)
        }
    })
}

#[component]
pub(super) fn MoveSheet(app: App, filter: Moves) -> impl IntoView {
    let found = Memo::new(move |_| {
        app.state.with(|s| {
            s.exercises
                .iter()
                .filter(|x| !x.archived && filter.fits(x))
                .count()
        })
    });
    view! {
        <SheetHead app title="Filter moves"/>
        <div class="sheet-body">
            {picks(app, "What you use", vec![(Kind::Machine, "Machine"), (Kind::FreeWeight, "Free weights"), (Kind::Bodyweight, "Bodyweight"), (Kind::Cardio, "Cardio")],
                move |k| filter.kinds.with(|l| l.contains(&k)), move |k| toggle(filter.kinds, k))}
            {picks(app, "What it trains", Area::ALL.map(|a| (a, a.name())).to_vec(),
                move |a| filter.areas.with(|l| l.contains(&a)), move |a| toggle(filter.areas, a))}
            <div class="duo gap-5">
                <button class="btn soft" disabled=move || filter.count() == 0 on:click=move |_| filter.clear()>"Clear"</button>
                <button class="btn" on:click=move |_| app.back()>{move || format!("Show {}", quantity(found.get(), "move"))}</button>
            </div>
        </div>
    }
}

#[component]
pub(super) fn PageSheet(app: App, page: Page) -> impl IntoView {
    use activity::Span;
    view! {
        <SheetHead app title="Show"/>
        <div class="sheet-body">
            <h2 class="label">"Period"</h2>
            {segments("Period", vec![(Span::Week, "Week".into()), (Span::Month, "Month".into()), (Span::Quarter, "3 months".into())],
                move || page.span.get(), move |s| page.span.set(s))}
            {picks(app, "On this page", vec![(Part::Highlights, "Highlights"), (Part::Today, "Today"), (Part::Calories, "Calories"), (Part::Weight, "Weight"), (Part::Favourites, "Most trained")],
                move |p| page.shows(p), move |p| toggle(page.hidden, p))}
            <button class="btn gap-5" on:click=move |_| app.back()>"Done"</button>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_move_with_muscles_is_in_an_area() {
        for x in AppState::default().exercises {
            let areas = Area::ALL
                .into_iter()
                .filter(|a| a.covers(&x.muscles))
                .count();
            assert!(
                areas > 0 || x.kind == Kind::Cardio,
                "{} {}",
                x.name,
                x.muscles
            );
        }
        assert!(!Area::Back.covers("Back of thighs") && Area::Legs.covers("Back of thighs"));
        assert!(Area::Back.covers("Back & arms") && Area::Arms.covers("Back & arms"));
    }
}
