mod account;
mod ota;
mod storage;

use burnout_core::widget_snapshot;
use serde_json::{Value, json};
use std::path::PathBuf;
use storage::{RESTORE, Result, STATE};
use tauri::{AppHandle, Manager, WebviewWindowBuilder, async_runtime};
use tokio::sync::Mutex;

struct Saves(Mutex<()>);

async fn blocking<T: Send + 'static>(
    job: impl FnOnce() -> Result<T> + Send + 'static,
) -> Result<T> {
    async_runtime::spawn_blocking(job)
        .await
        .map_err(|e| e.to_string())?
}

fn directory(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_data_dir()
        .map(|dir| dir.join("workouts"))
        .map_err(|e| e.to_string())
}

fn snapshot(state: &burnout_core::AppState) -> Result<String> {
    let today = chrono::Local::now().date_naive().to_string();
    serde_json::to_string(&widget_snapshot(state, &today)).map_err(|e| e.to_string())
}

// Widget preferences are intentionally outside the Android backup. Rebuild them
// at launch as well as after saves, without modifying a restored active workout.
async fn refresh_widget(app: &AppHandle, snapshot: String) {
    if let Err(e) = tauri_plugin_burnout::widget_update(app, snapshot).await {
        eprintln!("Widget update failed: {e}");
    }
}

#[tauri::command]
async fn load_state(app: AppHandle) -> Result<Option<String>> {
    let saves = app.state::<Saves>();
    let _guard = saves.0.lock().await;
    let handle = app.clone();
    let saved = blocking(move || {
        storage::load(&directory(&handle)?, STATE)?
            .map(|saved| Ok((saved.json, snapshot(&saved.state)?)))
            .transpose()
    })
    .await?;
    if let Some((json, snapshot)) = saved {
        refresh_widget(&app, snapshot).await;
        Ok(Some(json))
    } else {
        Ok(None)
    }
}

#[tauri::command]
async fn load_restore_point(app: AppHandle) -> Result<Option<String>> {
    let saves = app.state::<Saves>();
    let _guard = saves.0.lock().await;
    let handle = app.clone();
    blocking(move || Ok(storage::load(&directory(&handle)?, RESTORE)?.map(|saved| saved.json)))
        .await
}

#[tauri::command]
async fn save_restore_point(app: AppHandle, json: String) -> Result<()> {
    let saves = app.state::<Saves>();
    let _guard = saves.0.lock().await;
    let handle = app.clone();
    blocking(move || storage::save(&directory(&handle)?, RESTORE, &json).map(drop)).await
}

#[tauri::command]
async fn save_state(app: AppHandle, json: String, restore: Option<String>) -> Result<()> {
    let saves = app.state::<Saves>();
    let _guard = saves.0.lock().await;
    let handle = app.clone();
    let snapshot = blocking(move || {
        let state = storage::save_state(&directory(&handle)?, &json, restore.as_deref())?;
        snapshot(&state)
    })
    .await?;
    refresh_widget(&app, snapshot).await;
    Ok(())
}

#[tauri::command]
async fn load_sync(app: AppHandle) -> Result<Option<String>> {
    let saves = app.state::<Saves>();
    let _guard = saves.0.lock().await;
    let dir = directory(&app)?;
    blocking(move || storage::load_sync(&dir)).await
}

#[tauri::command]
async fn save_sync(app: AppHandle, json: String) -> Result<()> {
    let saves = app.state::<Saves>();
    let _guard = saves.0.lock().await;
    let dir = directory(&app)?;
    blocking(move || storage::save_sync(&dir, &json)).await
}

#[tauri::command]
async fn clear_sync(app: AppHandle) -> Result<()> {
    let saves = app.state::<Saves>();
    let _guard = saves.0.lock().await;
    let dir = directory(&app)?;
    blocking(move || storage::clear_sync(&dir)).await
}

#[tauri::command]
fn app_info(updates: tauri::State<'_, ota::Updates>) -> Value {
    let platform = if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        "desktop"
    };
    json!({
        "platform":platform,
        "app_version":env!("CARGO_PKG_VERSION"),
        "host_api":ota::HOST_API,
        "schema_version":burnout_core::SCHEMA_VERSION,
        "ui_version":updates.version(),
        "ota_configured":ota::configured(),
        "ota_progress":true,
        "ota_apply":ota::CAN_APPLY
    })
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let mut context = tauri::generate_context!();
    let updates = ota::Updates::default();
    ota::wrap(&mut context, updates.clone());
    let builder = tauri::Builder::default();
    #[cfg(target_os = "ios")]
    let builder = builder.on_web_content_process_terminate(|webview| {
        // This replaces Wry's automatic reload. Never wait for storage or a
        // command holding the index lock on WebKit's main thread.
        let generation = webview.state::<ota::Updates>().unconfirmed_generation();
        let page = webview.clone();
        async_runtime::spawn(async move {
            let app = page.app_handle();
            let updates = app.state::<ota::Updates>();
            if let Err(e) = updates.recover_crash(app, generation).await {
                eprintln!("Could not recover the interface: {e}");
            }
            // Tauri dispatches reload to the main thread.
            if let Err(e) = page.reload() {
                eprintln!("Could not reload the interface: {e}");
            }
        });
    });
    // iOS can resume the same live page without a WebKit visibility transition.
    #[cfg(target_os = "ios")]
    let builder = builder.on_window_event(|window, event| {
        if matches!(event, tauri::WindowEvent::Resumed)
            && let Some(page) = window.get_webview_window(window.label())
        {
            let _ = page.eval("window.dispatchEvent(new Event('burnout-resume'))");
        }
    });
    builder
        .plugin(tauri_plugin_burnout::init())
        .manage(Saves(Mutex::new(())))
        .manage(account::Account::default())
        .manage(updates.clone())
        .invoke_handler(tauri::generate_handler![
            account::account_info,
            account::account_request,
            account::account_forget,
            load_sync,
            save_sync,
            clear_sync,
            account::wipe_account_data,
            load_state,
            save_state,
            load_restore_point,
            save_restore_point,
            app_info,
            ota::ota_check,
            ota::ota_apply,
            ota::ota_ready
        ])
        .setup(move |app| {
            // Select the verified asset map before the first page request.
            let handle = app.handle().clone();
            async_runtime::spawn_blocking(move || {
                if let Err(e) = updates.prepare(&handle) {
                    eprintln!("Using embedded UI: {e}");
                }
                let window = handle.config().app.windows[0].clone();
                let app = handle.clone();
                handle
                    .run_on_main_thread(move || {
                        WebviewWindowBuilder::from_config(&app, &window)
                            .map(|builder| {
                                // A warm reload uses the same URLs for index.html
                                // and platform.js, even when their bytes changed.
                                #[cfg(target_os = "ios")]
                                let builder = builder.on_web_resource_request(|_, response| {
                                    response.headers_mut().insert(
                                        tauri::http::header::CACHE_CONTROL,
                                        tauri::http::HeaderValue::from_static("no-store"),
                                    );
                                });
                                builder.on_navigation(|url| {
                                    matches!(
                                        (url.scheme(), url.host_str()),
                                        ("tauri", Some("localhost"))
                                            | ("https", Some("tauri.localhost"))
                                    )
                                })
                            })
                            .and_then(|builder| builder.build())
                            .expect("Cannot open Burnout window");
                    })
                    .expect("Cannot schedule Burnout window");
            });
            Ok(())
        })
        .run(context)
        .expect("Cannot run Burnout");
}
