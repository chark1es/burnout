//! Tauri forwards authorized mobile commands to their lowerCamelCase native methods.
use tauri::{
    AppHandle, Runtime,
    plugin::{Builder, TauriPlugin},
};
#[cfg(mobile)]
use tauri::{Manager, plugin::PluginHandle};

#[cfg(target_os = "ios")]
tauri::ios_plugin_binding!(init_plugin_burnout);

#[cfg(mobile)]
struct Device<R: Runtime>(PluginHandle<R>);

pub fn init<R: Runtime>() -> TauriPlugin<R> {
    let builder = Builder::new("burnout");
    #[cfg(mobile)]
    let builder = builder.setup(|app, api| {
        #[cfg(target_os = "android")]
        let device = api.register_android_plugin("dev.spwnd.burnout.plugin", "BurnoutPlugin")?;
        #[cfg(target_os = "ios")]
        let device = api.register_ios_plugin(init_plugin_burnout)?;
        app.manage(Device(device));
        Ok(())
    });
    #[cfg(desktop)]
    let builder = builder.invoke_handler(|invoke| {
        use serde_json::{Value, json};
        let result = match invoke.message.command() {
            "health_status" | "health_request" => json!({"status": "unavailable"}),
            "location_read" => json!({"status":"unavailable"}),
            "health_read" => json!({"samples":[]}),
            "timer_schedule" => json!({"scheduled":false}),
            "share_file" => json!({"shared":false}),
            "pick_file" => json!({}),
            "health_open_settings" | "widget_update" | "timer_cancel" | "haptic" => Value::Null,
            _ => return false,
        };
        invoke.resolver.resolve(result);
        true
    });
    builder.build()
}

/// The webview has no permission to write arbitrary data into the widget container.
pub async fn widget_update<R: Runtime>(app: &AppHandle<R>, snapshot: String) -> Result<(), String> {
    #[cfg(mobile)]
    app.state::<Device<R>>()
        .0
        .run_mobile_plugin_async::<serde_json::Value>(
            "widgetUpdate",
            serde_json::json!({ "snapshot": snapshot }),
        )
        .await
        .map_err(|e| e.to_string())?;
    #[cfg(desktop)]
    let _ = (app, snapshot);
    Ok(())
}

// These native commands intentionally have no WebView ACL grants. Only Rust's
// PluginHandle can reach them. Do not propagate native error payloads.
#[cfg(mobile)]
async fn private_call<R: Runtime>(
    app: &AppHandle<R>,
    command: &'static str,
    args: serde_json::Value,
) -> Result<serde_json::Value, String> {
    app.state::<Device<R>>()
        .0
        .run_mobile_plugin_async(command, args)
        .await
        .map_err(|_| "Could not access private device storage.".to_string())
}

pub async fn read_token<R: Runtime>(app: &AppHandle<R>) -> Result<Option<String>, String> {
    #[cfg(mobile)]
    {
        let value = private_call(app, "readToken", serde_json::json!({})).await?;
        Ok(value["token"].as_str().map(str::to_owned))
    }
    #[cfg(desktop)]
    {
        let _ = app;
        Ok(None)
    }
}

pub async fn store_token<R: Runtime>(
    app: &AppHandle<R>,
    token: Option<&str>,
) -> Result<(), String> {
    #[cfg(mobile)]
    private_call(app, "storeToken", serde_json::json!({"token":token})).await?;
    #[cfg(desktop)]
    {
        let _ = app;
        if token.is_some() {
            return Err("Secure storage is unavailable.".into());
        }
    }
    Ok(())
}

pub async fn clear_device_data<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    #[cfg(mobile)]
    private_call(app, "clearDeviceData", serde_json::json!({})).await?;
    #[cfg(desktop)]
    let _ = app;
    Ok(())
}
