#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    nyamote_bridge_app::run(tauri::generate_context!(), nyamote_bridge_app::Extra::default());
}
