#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use transfer_core::protocol::DEFAULT_PORT;

#[tauri::command]
fn engine_version() -> String {
    format!("transfer-core (port {DEFAULT_PORT})")
}

#[tauri::command]
async fn serve(dir: String) -> Result<String, String> {
    // P2: spawn receiver loop on a background task; report progress
    // via Tauri events (`TransferSnapshot`). Placeholder for P0 scaffold.
    let _ = dir;
    Ok("serve P2 placeholder".into())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![engine_version, serve])
        .run(tauri::generate_context!())
        .expect("error while running EasyTransfer");
}
