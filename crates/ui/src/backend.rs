use burnout_core::*;
use serde_json::{Value, json};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub(crate) fn native() -> bool;
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn android() -> bool;
    /// Whether a finger may drag the top screen or sheet away.
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn draggable(on: bool);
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
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=focusComposer)]
    pub fn focus_composer();
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=focusFab)]
    pub fn focus_fab();
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=focusField)]
    pub fn focus_field(detail: bool);
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=fitComposer)]
    pub fn fit_composer(field: &web_sys::HtmlTextAreaElement);
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=newestWeek)]
    pub fn newest_week();
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=scrollTop)]
    pub fn scroll_top();
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=showLatest)]
    pub fn show_latest();
    #[wasm_bindgen(js_namespace=BurnoutPlatform,js_name=showMeal)]
    pub fn show_meal(id: &str);
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn draft() -> Option<String>;
    /// Nothing to keep removes what was there. Fails when storage is full.
    #[wasm_bindgen(catch,js_namespace=BurnoutPlatform,js_name=keepDraft)]
    pub fn keep_draft(text: &str) -> Result<(), JsValue>;
    /// Change tabs under one panel that grows or shrinks to fit.
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn slide(from: u8, to: u8);
    /// True once after a finger already moved the screen away.
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn swiped() -> bool;
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn calm() -> bool;
    #[wasm_bindgen(js_namespace=BurnoutPlatform)]
    pub fn theme(name: &str, bars: &str);
    #[wasm_bindgen(catch,js_namespace=BurnoutPlatform)]
    pub async fn copy(text: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_namespace=BurnoutPlatform)]
    pub async fn photo(file: JsValue) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_namespace=BurnoutPlatform)]
    async fn invoke(command: &str, args: &str) -> Result<JsValue, JsValue>;
    #[wasm_bindgen(catch,js_namespace=BurnoutPlatform,js_name=otaCheck)]
    async fn ota_check_js(
        on_progress: &js_sys::Function,
        supports_progress: bool,
    ) -> Result<JsValue, JsValue>;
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
pub fn locale() -> String {
    web_sys::window()
        .and_then(|w| w.navigator().language())
        .unwrap_or_else(|| "en".into())
}
/// Shown in the list of sessions, so people recognise their own phone.
pub fn device() -> String {
    let agent = web_sys::window()
        .and_then(|w| w.navigator().user_agent().ok())
        .unwrap_or_default();
    ["iPhone", "iPad", "Android", "Mac", "Windows", "Linux"]
        .into_iter()
        .find(|name| agent.contains(name))
        .unwrap_or("Browser")
        .into()
}
pub fn phone_dark() -> bool {
    web_sys::window()
        .and_then(|w| w.match_media("(prefers-color-scheme: dark)").ok().flatten())
        .is_some_and(|q| q.matches())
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
/// Translate failures at the device boundary. Native errors can include a
/// full URL, a local path, or platform-specific troubleshooting details.
pub(super) fn user_message(command: &str) -> &'static str {
    match command {
        "load_state" => "Make sure your device is unlocked and try opening Burnout again.",
        "save_state" => "Check that your device has free space and try again.",
        "account_request" | "account_info" => {
            "Couldn’t reach Burnout. Check your connection and try again."
        }
        "load_sync" | "save_sync" | "clear_sync" => {
            "Couldn’t update sync details on this device. Check free space and try again."
        }
        "wipe_account_data" => "Couldn’t remove your data from this device. Try again.",
        "load_restore_point" => {
            "Couldn’t read your previous workouts. Reopen Settings and try again."
        }
        "save_restore_point" => {
            "Couldn’t save a copy of your workouts. Free up some space and try again."
        }
        "ota_check" => "Couldn't check for updates. Check your connection and try again.",
        "app_info" => "Couldn’t load update settings. Reopen Burnout and try again.",
        "plugin:burnout|timer_schedule" => {
            "Couldn’t set a rest reminder. Keep Burnout open to follow the timer."
        }
        "plugin:burnout|timer_cancel" => {
            "Couldn’t cancel the last rest reminder. You can ignore it if it appears."
        }
        "plugin:burnout|health_status" => {
            "Couldn’t check health access. Tap Refresh access to try again."
        }
        "plugin:burnout|health_request" => {
            "Couldn’t request health access. Reopen Settings and try again."
        }
        "plugin:burnout|health_open_settings" => {
            "Couldn’t open health settings. Manage access in your device settings."
        }
        "plugin:burnout|health_read" => "Couldn’t read health data. Check access in Settings.",
        "plugin:burnout|location_read" => "Couldn’t find your location. Try again in a moment.",
        "plugin:burnout|share_file" => "Couldn’t share the backup. Try exporting it again.",
        "plugin:burnout|pick_file" => {
            "Couldn’t open the backup. Choose a readable Burnout file up to 20 MB."
        }
        _ => "Couldn’t finish this action. Please try again.",
    }
}

pub fn failure(command: &str, detail: impl std::fmt::Display) -> String {
    leptos::logging::warn!("{command} failed: {detail}");
    user_message(command).into()
}

pub async fn call(command: &str, args: Value) -> Result<Value, String> {
    let args = args.to_string();
    let value = if native() {
        Tauri.run(command, &args).await
    } else {
        Browser.run(command, &args).await
    };
    decode_reply(command, value)
}

pub async fn ota_check(
    supports_progress: bool,
    mut on_progress: impl FnMut(Value) + 'static,
) -> Result<Value, String> {
    let cb = Closure::<dyn FnMut(String)>::new(move |raw: String| {
        if let Ok(value) = serde_json::from_str::<Value>(&raw) {
            on_progress(value);
        }
    });
    let result = ota_check_js(cb.as_ref().unchecked_ref(), supports_progress).await;
    drop(cb);
    decode_reply("ota_check", result)
}

fn decode_reply(command: &str, result: Result<JsValue, JsValue>) -> Result<Value, String> {
    let value = result.map_err(|error| failure(command, format_args!("{error:?}")))?;
    serde_json::from_str(&value.as_string().unwrap_or_default())
        .map_err(|error| failure(command, error))
}
/// Talk to the Burnout service. The host attaches the session.
pub async fn request<T: serde::de::DeserializeOwned>(
    method: &str,
    path: &str,
    body: &impl serde::Serialize,
) -> Result<T, burnout_api::ApiError> {
    use burnout_api::{ApiError, ErrorCode, ErrorResponse};
    let lost = |message: &str| ApiError {
        code: ErrorCode::Unknown,
        message: message.into(),
        retry_after_s: None,
    };
    let offline = "Couldn’t reach Burnout. Check your connection and try again.";
    let body = serde_json::to_value(body).unwrap_or_default();
    let mut args = json!({"method":method,"path":path});
    if !body.is_null() {
        args["body"] = body
    }
    let reply = call("account_request", args)
        .await
        .map_err(|_| lost(offline))?;
    let content = reply["body"].clone();
    if reply["status"]
        .as_u64()
        .is_some_and(|s| (200..300).contains(&s))
    {
        return serde_json::from_value(content).map_err(|e| {
            leptos::logging::warn!("Unexpected reply to {path}: {e}");
            lost("Burnout sent something this version can’t read. Try updating the app.")
        });
    }
    Err(serde_json::from_value::<ErrorResponse>(content)
        .map(|e| e.error)
        .unwrap_or_else(|_| lost(offline)))
}
pub async fn plugin(name: &str, args: Value) -> Result<Value, String> {
    call(&format!("plugin:burnout|{name}"), args).await
}
pub fn encode(state: &AppState) -> Result<String, String> {
    validate(state)?;
    serde_json::to_string(state).map_err(|e| failure("save_state", e))
}
pub fn decode(command: &str, data: &str) -> Result<AppState, String> {
    let s = serde_json::from_str(data).map_err(|e| failure(command, e))?;
    validate(&s).map_err(|e| failure(command, e))?;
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
    match stored {
        Value::String(data) => decode("load_state", &data),
        Value::Null => Ok(state),
        _ => Err(failure("load_state", "invalid response")),
    }
}
fn preview_data() -> AppState {
    let mut s = AppState::default();
    s.settings.onboarded = true;
    s.settings.streak_rest_days = 2;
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
    s.settings.food_mode = FoodMode::Estimate;
    s.settings.journal_consent = true;
    s.settings.kcal_target = Some(2200);
    s.settings.protein_target_mg = Some(110_000);
    let meals = [
        (
            0,
            8,
            "Porridge with banana",
            342,
            11,
            62,
            6,
            FoodSource::Estimate,
        ),
        (0, 11, "Flat white", 120, 6, 10, 6, FoodSource::Manual),
        (
            0,
            13,
            "Chicken wrap and a side salad",
            512,
            41,
            44,
            17,
            FoodSource::Estimate,
        ),
        (
            0,
            16,
            "Greek yoghurt, honey",
            218,
            17,
            24,
            5,
            FoodSource::Manual,
        ),
        (
            1,
            8,
            "Two eggs on toast",
            336,
            19,
            28,
            16,
            FoodSource::Estimate,
        ),
        (
            1,
            13,
            "Lentil soup, bread",
            465,
            22,
            74,
            8,
            FoodSource::Estimate,
        ),
        (
            1,
            19,
            "Salmon, rice, broccoli",
            640,
            42,
            61,
            23,
            FoodSource::Estimate,
        ),
        (
            2,
            12,
            "Leftover chilli",
            540,
            34,
            52,
            20,
            FoodSource::Manual,
        ),
    ];
    // Earlier days repeat these meals, with a day missed now and then.
    let earlier = (3..90)
        .filter(|back| back % 11 != 0)
        .flat_map(|back| (0..4).map(move |i| (back, i)))
        .map(|(back, i)| {
            let (_, hour, name, kcal, p, c, f, source) = meals[(back as usize * 3 + i) % 8];
            let more = 100 + ((back * 13 + i as u64 * 7) % 40) as u32;
            (
                back,
                hour,
                name,
                kcal * more / 100,
                p * more / 100,
                c * more / 100,
                f * more / 100,
                source,
            )
        })
        .collect::<Vec<_>>();
    let mut body = Body {
        height_mm: Some(1_780),
        birth_year: Some(1992),
        activity: Activity::Medium,
        goal: Goal::Lose,
        ..Body::default()
    };
    for back in (2..170).step_by(6) {
        let grams = 78_400 + back as u32 * 28 + (back * 37 % 9) as u32 * 90;
        body.weigh(&(day - Days::new(back)).to_string(), grams)
            .unwrap();
    }
    s.settings.body = Some(body);
    for (i, (back, hour, name, kcal, p, c, f, source)) in
        meals.into_iter().chain(earlier).enumerate()
    {
        let date = day - Days::new(back);
        let at_ms = date
            .and_hms_opt(hour, 20, 0)
            .unwrap()
            .and_utc()
            .timestamp_millis()
            - offset as i64 * 60_000;
        s.add_food(FoodEntry {
            id: format!("food-{i}"),
            day: date.to_string(),
            tz_offset_min: offset,
            at_ms,
            name: name.into(),
            detail: String::new(),
            nutrition: Nutrition {
                kcal,
                protein_mg: p * 1000,
                carbs_mg: c * 1000,
                fat_mg: f * 1000,
                fiber_mg: Some(4000),
                sugar_mg: Some(6000),
                sat_fat_mg: Some(2000),
                sodium_mg: Some(310),
            },
            source,
            edited: false,
            items: vec![],
        })
        .unwrap();
    }
    s
}
