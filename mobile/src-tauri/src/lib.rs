//! Nyamote phone app. The UI is the SvelteKit dashboard (web/build) running in app mode: it talks
//! to the server the user picked with a Bearer token. This side adds what a web page cannot do:
//! system notifications and opening shared panel links (`https://nyamote.lewdreality.com/p/...`
//! or `nyamote://p/...`) in the app.

use std::sync::Mutex;

use tauri::{AppHandle, Emitter, Manager, State, Url};
use tauri_plugin_deep_link::DeepLinkExt;
use tauri_plugin_notification::{NotificationExt, PermissionState};

/// The web host whose panel links the app claims.
pub const LINK_HOST: &str = "nyamote.lewdreality.com";
/// Custom scheme for links on desktops and as a fallback on phones.
pub const LINK_SCHEME: &str = "nyamote";

/// A link the app was opened with before the UI was ready to listen for it.
#[derive(Default)]
struct PendingLink(Mutex<Option<String>>);

/// Turns an opened link into an in-app path such as `/p/abc`. Only shared panel links count.
pub fn link_path(url: &Url) -> Option<String> {
    let path = match url.scheme() {
        "https" if url.host_str() == Some(LINK_HOST) => url.path().to_string(),
        // nyamote://p/abc puts "p" in the host slot; nyamote:///p/abc keeps it in the path.
        LINK_SCHEME => match url.host_str() {
            Some(h) if !h.is_empty() => format!("/{h}{}", url.path()),
            _ => url.path().to_string(),
        },
        _ => return None,
    };
    let slug = path.strip_prefix("/p/")?.trim_end_matches('/');
    let ok = !slug.is_empty()
        && slug.len() <= 64
        && slug.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    ok.then(|| format!("/p/{slug}"))
}

fn open_links(app: &AppHandle, urls: Vec<Url>) {
    for url in urls {
        if let Some(path) = link_path(&url) {
            *app.state::<PendingLink>().0.lock().unwrap() = Some(path.clone());
            let _ = app.emit("open-path", path);
        }
    }
}

/// Shows a system notification, asking for permission the first time.
#[tauri::command]
fn notify(app: AppHandle, title: String, body: String) -> Result<(), String> {
    let n = app.notification();
    let mut state = n.permission_state().map_err(|e| e.to_string())?;
    if matches!(state, PermissionState::Prompt | PermissionState::PromptWithRationale) {
        state = n.request_permission().map_err(|e| e.to_string())?;
    }
    if state != PermissionState::Granted {
        return Ok(());
    }
    n.builder().title(title).body(&body).large_body(&body).icon("ic_notify").show().map_err(|e| e.to_string())
}

/// The link the app was opened with, once. The UI asks at start-up.
#[tauri::command]
fn take_link(pending: State<'_, PendingLink>) -> Option<String> {
    pending.0.lock().unwrap().take()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_deep_link::init())
        .manage(PendingLink::default())
        .invoke_handler(tauri::generate_handler![notify, take_link])
        .setup(|app| {
            let handle = app.handle().clone();
            // Desktop builds register the custom scheme at run time; phones declare it in the manifest.
            #[cfg(desktop)]
            let _ = app.deep_link().register(LINK_SCHEME);
            if let Ok(Some(urls)) = app.deep_link().get_current() {
                open_links(&handle, urls);
            }
            let h = handle.clone();
            app.deep_link().on_open_url(move |event| open_links(&h, event.urls()));
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("error while running the Nyamote app");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(s: &str) -> Option<String> {
        link_path(&Url::parse(s).unwrap())
    }

    #[test]
    fn panel_links_become_paths() {
        assert_eq!(p("https://nyamote.lewdreality.com/p/abc123").as_deref(), Some("/p/abc123"));
        assert_eq!(p("https://nyamote.lewdreality.com/p/my-room/").as_deref(), Some("/p/my-room"));
        assert_eq!(p("nyamote://p/abc").as_deref(), Some("/p/abc"));
        assert_eq!(p("nyamote:///p/abc").as_deref(), Some("/p/abc"));
    }

    #[test]
    fn other_links_are_ignored() {
        assert_eq!(p("https://example.com/p/abc"), None);
        assert_eq!(p("http://nyamote.lewdreality.com/p/abc"), None);
        assert_eq!(p("https://nyamote.lewdreality.com/panels/1"), None);
        assert_eq!(p("https://nyamote.lewdreality.com/p/"), None);
        assert_eq!(p("https://nyamote.lewdreality.com/p/a%2Fb"), None);
        assert_eq!(p("nyamote://p/a/b"), None);
    }
}
