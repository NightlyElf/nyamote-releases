// On a phone the app starts from `nyamote_mobile_lib::run` (the mobile entry point). This binary
// runs the same app on a desktop, which is handy for trying the UI and the deep-link routing.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    nyamote_mobile_lib::run()
}
