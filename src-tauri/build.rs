fn main() {
    println!("cargo:rerun-if-env-changed=BURNOUT_API_URL");
    println!("cargo:rerun-if-env-changed=BURNOUT_OTA_URL");
    println!("cargo:rerun-if-env-changed=BURNOUT_OTA_PUBKEY");
    tauri_build::build()
}
