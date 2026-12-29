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
