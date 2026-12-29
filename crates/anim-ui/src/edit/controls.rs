use super::*;

fn slider(
    e: Editor,
    label: &'static str,
    max: u32,
    value: impl Fn(&Draft) -> u32 + Copy + Send + Sync + 'static,
    display: impl Fn(&Draft) -> String + Copy + Send + Sync + 'static,
    set: impl Fn(&mut Draft, u32) + Copy + 'static,
) -> impl IntoView {
    view! {
        <label class="anim-slider">
            <span>{label}</span>
            <span aria-hidden="true">{move || e.draft.with(display)}</span>
            <input type="range" min=0 max=max step="1"
                prop:value=move || e.draft.with(value).to_string()
                aria-valuetext=move || e.draft.with(display)
                on:input=move |ev| {
                    if let Ok(v) = event_target_value(&ev).parse::<u32>() {
                        e.change(Some(label), |d| set(d,v.min(max)));
                    }
                }
                on:change=move |_| e.end_group() />
        </label>
    }
}

pub(super) fn timing(e: Editor) -> impl IntoView {
    // A logarithmic scale puts 1× at the center and covers 0.1× to 10×.
    let mean = |d: &Draft| {
        let frames = &d.animation.keyframes;
        frames.iter().map(|k| k.move_ms as f64).sum::<f64>() / frames.len() as f64
    };
    let speed = slider(
        e,
        "Speed",
        100,
        move |d| (50. - 50. * (mean(d) / 1000.).log10()).round() as u32,
        move |d| format!("{:.2}×", 1000. / mean(d)),
        move |d, v| {
            // Keep the relative pace of the lifting and lowering phases.
            let ratio = 10000. * 10f64.powf(-(v as f64) / 50.) / mean(d);
            for k in &mut d.animation.keyframes {
                let ms = (k.move_ms as f64 * ratio).round() as u32;
                k.move_ms = ms.clamp(*MOVE_RANGE.start(), *MOVE_RANGE.end());
            }
        },
    );
    let hold = slider(
        e,
        "Hold",
        MAX_HOLD_MS / 50,
        |d| d.frame().hold_ms / 50,
        |d| match d.frame().hold_ms {
            0 => "No hold".into(),
            1000 => "1 second".into(),
            ms => format!("{} seconds", ms as f32 / 1000.),
        },
        |d, v| d.frame_mut().hold_ms = v * 50,
    );
    view! { <div class="anim-timing">{speed}{hold}</div> }
}

fn proportion(
    e: Editor,
    label: &'static str,
    field: fn(&mut FigureStyle) -> &mut f32,
) -> impl IntoView {
    let read = move |d: &Draft| {
        let mut style = d.animation.figure;
        (*field(&mut style) * 100.).round() as u32
    };
    slider(
        e,
        label,
        50,
        move |d| read(d).saturating_sub(75),
        move |d| format!("{}%", read(d)),
        move |d, v| *field(&mut d.animation.figure) = (v + 75) as f32 / 100.,
    )
}

const PROPS: [(Prop, &str); 7] = [
    (Prop::None, "None"),
    (Prop::Barbell, "Barbell"),
    (Prop::Dumbbells, "Dumbbells"),
    (Prop::Cable, "Cable and handle"),
    (Prop::Bench, "Bench"),
    (Prop::BenchDumbbells, "Bench and dumbbells"),
    (Prop::Seat, "Machine seat"),
];
const INKS: [(Ink, &str); 5] = [
    (Ink::Inherit, "Match the screen"),
    (Ink::Straw, "Straw"),
    (Ink::Bronze, "Bronze"),
    (Ink::Violet, "Violet"),
    (Ink::Blue, "Blue"),
];

fn choice<T: Copy + PartialEq + Sync + Send + 'static>(
    e: Editor,
    label: &'static str,
    options: &'static [(T, &'static str)],
    get: fn(&Animation) -> T,
    set: fn(&mut Animation, T),
) -> impl IntoView {
    view! {
        <label class="anim-field">{label}
            <select prop:value=move || e.draft.with(|d| {
                options.iter().position(|(v, _)| *v == get(&d.animation)).unwrap_or_default().to_string()
            }) on:change=move |ev| {
                if let Ok(i) = event_target_value(&ev).parse::<usize>()
                    && let Some(&(v, _)) = options.get(i) {
                    e.change(None, |d| set(&mut d.animation, v));
                }
            }>
                {options.iter().enumerate().map(|(i, &(_, text))| view! {
                    <option value=i.to_string()>{text}</option>
                }).collect_view()}
            </select>
        </label>
    }
}

pub(super) fn figure(e: Editor) -> impl IntoView {
    view! {
        <details class="anim-figure">
            <summary>"Figure"</summary>
            {choice(e, "Equipment", &PROPS, |a| a.prop, |a,v| a.prop = v)}
            {choice(e, "Colour", &INKS, |a| a.figure.colour, |a,v| a.figure.colour = v)}
            {proportion(e, "Height", |s| &mut s.height)}
            {proportion(e, "Arms and legs", |s| &mut s.limbs)}
            {proportion(e, "Torso", |s| &mut s.torso)}
            {proportion(e, "Head", |s| &mut s.head)}
            {slider(e, "Line thickness", 9,
                |d| (d.animation.figure.thickness.round() as u32).saturating_sub(5),
                |d| format!("{:.0}", d.animation.figure.thickness),
                |d,v| d.animation.figure.thickness = (v+5) as f32)}
        </details>
    }
}
