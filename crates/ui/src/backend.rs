use burnout_core::*;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    fn native() -> bool;
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    fn demo() -> String;
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn id() -> String;
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn prime();
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn cue();
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn ready();
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=focusScreen)]
    pub fn focus_screen();
    #[wasm_bindgen(catch,js_namespace=BurnoutPlatform)]
    async fn invoke(command: &str, args: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_namespace=BurnoutPlatform)]
    async fn browser(command: &str, args: &str) -> Result<JsValue, JsValue>;
}
pub fn now() -> i64 {
    js_sys::Date::now() as i64
}
pub fn offset() -> i32 {
    -(js_sys::Date::new_0().get_timezone_offset() as i32)
}
pub fn today() -> String {
    local_day(now(), offset()).unwrap_or_else(|_| "1970-01-01".into())
}
pub fn guessed_unit() -> Unit {
    let locale = web_sys::window()
        .unwrap()
        .navigator()
        .language()
        .unwrap_or_default();
    if locale.ends_with("-US") || locale.ends_with("-LR") {
        Unit::Lb
    } else {
        Unit::Kg
    }
}
trait Backend {
    async fn run(&self, command: &str, args: &str) -> Result<JsValue, JsValue>;
}
struct Tauri;
struct Browser;
impl Backend for Tauri {
    async fn run(&self, command: &str, args: &str) -> Result<JsValue, JsValue> {
        invoke(command, args).await
    }
}
impl Backend for Browser {
    async fn run(&self, command: &str, args: &str) -> Result<JsValue, JsValue> {
        browser(command, args).await
    }
}
pub async fn call(command: &str, args: Value) -> Result<Value, String> {
    let args = args.to_string();
    let value = if native() {
        Tauri.run(command, &args).await
    } else {
        Browser.run(command, &args).await
    }
    .map_err(|e| {
        e.as_string()
            .or_else(|| {
                js_sys::Reflect::get(&e, &"message".into())
                    .ok()?
                    .as_string()
            })
            .unwrap_or_else(|| "This action could not be completed.".into())
    })?;
    serde_json::from_str(&value.as_string().unwrap_or_default())
        .map_err(|_| "Unexpected response from the device.".into())
}
pub async fn plugin(name: &str, args: Value) -> Result<Value, String> {
    call(&format!("plugin:burnout|{name}"), args).await
}
pub fn decode(data: &str) -> Result<AppState, String> {
    let s = serde_json::from_str(data).map_err(|_| "The saved workout file could not be read.")?;
    validate(&s)?;
    Ok(s)
}
pub async fn load() -> Result<AppState, String> {
    let mut state = AppState::default();
    state.settings.unit = guessed_unit();
    if !native() {
        match demo().as_str() {
            "1" => return Ok(preview_data()),
            "empty" => return Ok(state),
            _ => {}
        }
    }
    let stored = call("load_state", json!({})).await?;
    match stored.as_str() {
        Some(data) => decode(data),
        None => Ok(state),
    }
}
fn preview_data() -> AppState {
    let mut s = AppState::default();
    s.settings.onboarded = true;
    s.settings.streak_rest_days = 1;
    let day = today().parse::<NaiveDate>().unwrap();
    let offset = offset();
    for d in (1..176).rev() {
        if d > 9 && (d * 73 + d * d * 5) % 19 > 7 || d == 10 || d <= 9 && d % 2 == 0 {
            continue;
        }
        let date = day - Days::new(d);
        let ms = date
            .and_hms_opt(17, 10, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
            - offset as i64 * 60_000;
        s.start(format!("session-{d}"), ms, offset).unwrap();
        let n = if d == 1 { 11 } else { 3 + (d * 7 + d * d) % 15 };
        for i in 0..n {
            let (x, base, step) = match (i / 3 + d / 3) % 6 {
                0 => ("chest-press", 15_000, 2_500),
                1 => ("squat", 0, 0),
                2 => ("lat-pulldown", 20_000, 2_500),
                3 => ("seated-row", 15_000, 2_500),
                4 => ("leg-press", 35_000, 5_000),
                _ => ("curl", 4000, 500),
            };
            s.select(x).unwrap();
            // Add reps before the next weight increment. Later sets tend to
            // be shorter and some sessions intentionally repeat a lighter load.
            let elapsed = (175 - d) as u32;
            let cycle = (elapsed / 24).saturating_sub(u32::from(d % 11 == 3));
            let weight = base + cycle * step;
            let goal = if x == "squat" {
                6 + elapsed / 19 + u32::from(d % 3 == 1) - u32::from(d % 5 == 0)
            } else {
                8 + (elapsed % 24) / 6 + u32::from(d % 4 == 1)
            };
            s.log(
                format!("set-{d}-{i}"),
                goal - (i % 3) as u32,
                weight,
                ms + 120000 * (i as i64 + 1),
            )
            .unwrap();
        }
        s.finish(ms + 120000 * (n as i64 + 1));
    }
    s
}
