fn main() {
    tauri_plugin::Builder::new(&[
        "health_status",
        "health_request",
        "health_read",
        "health_open_settings",
        "widget_update",
        "timer_schedule",
        "timer_cancel",
        "share_file",
        "pick_file",
        "photo_read",
        "haptic",
    ])
    .android_path("android")
    .ios_path("ios")
    .build();
}
