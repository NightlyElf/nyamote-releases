//! The desktop bridge window, tray icon and start-with-Windows switch. Everything else lives in
//! `nyamote-bridge-core`; this file only passes commands in and status out.

use std::path::PathBuf;
use std::sync::Mutex;

use nyamote_bridge::engine::Link;
use nyamote_bridge::integrations::{self, steamvr, IntegrationSettings};
use nyamote_bridge::runtime::Ports;
use nyamote_bridge::sync::{Pick, SyncCmd};
use nyamote_bridge::{pair, reports, start, Command, Handle, Options, Settings, Status, UiEvent};
use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent};
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};

const MINIMIZED: &str = "--minimized";
/// The window hears of changes at most this often.
const WINDOW_EVERY: std::time::Duration = std::time::Duration::from_millis(100);

/// What another program built on this one adds.
#[derive(Default)]
pub struct Extra {
    pub plugin: Option<tauri::plugin::TauriPlugin<tauri::Wry>>,
    /// It isn't in Nyamote's releases, so they can't update it.
    pub own_build: bool,
}

/// The bridge, for an [`Extra`]'s plugin.
pub fn bridge(app: &AppHandle) -> Handle {
    app.state::<App>().bridge.clone()
}

/// The paired server and this PC's token, for an [`Extra`]'s plugin.
pub fn login(app: &AppHandle) -> Result<(String, String), String> {
    server_login(&app.state::<App>())
}

/// Where the bridge keeps its files.
pub fn data_dir(app: &AppHandle) -> PathBuf {
    app.state::<App>().data_dir.clone()
}

struct App {
    own_build: bool,
    data_dir: PathBuf,
    settings: Mutex<Settings>,
    bridge: Handle,
}

#[derive(Serialize)]
struct Snapshot {
    status: Status,
    ports: Ports,
    version: &'static str,
    paired: bool,
    autostart: bool,
    start_in_tray: bool,
    quit_on_close: bool,
    /// Without secrets: an OpenShock token shows only as present.
    integrations: IntegrationSettings,
}

type CmdResult<T> = Result<T, String>;

#[tauri::command]
fn snapshot(app: AppHandle, state: State<'_, App>) -> Snapshot {
    // Lock once: two `lock()` calls in one expression keep the first guard alive and hang the window.
    let (paired, start_in_tray, quit_on_close, integrations) = {
        let s = state.settings.lock().unwrap();
        (s.paired(), s.start_in_tray, s.quit_on_close, s.integrations.redacted())
    };
    Snapshot {
        status: state.bridge.status(),
        ports: state.bridge.ports.clone(),
        version: env!("CARGO_PKG_VERSION"),
        paired,
        autostart: app.autolaunch().is_enabled().unwrap_or(false),
        start_in_tray,
        quit_on_close,
        integrations,
    }
}

/// Save the Integrations page. The OpenShock token, the PiShock key and share
/// codes have their own commands, so a stale window cannot change them. The window may remove a
/// PiShock shocker, but not add one.
#[tauri::command]
fn set_integrations(state: State<'_, App>, mut integrations: IntegrationSettings) -> CmdResult<IntegrationSettings> {
    let mut s = state.settings.lock().unwrap();
    let old = &s.integrations;
    integrations.adult.openshock.token = old.adult.openshock.token.clone();
    integrations.adult.pishock.apikey = old.adult.pishock.apikey.clone();
    integrations.adult.chaster.token = old.adult.chaster.token.clone();
    integrations.adult.emlalock.apikey = old.adult.emlalock.apikey.clone();
    integrations.heart_rate.pulsoid_token = old.heart_rate.pulsoid_token.clone();
    integrations.heart_rate.hyperate_key = old.heart_rate.hyperate_key.clone();
    integrations.xsoverlay.wrist_key = old.xsoverlay.wrist_key.clone();
    if integrations.xsoverlay.wrist && integrations.xsoverlay.wrist_key.is_none() {
        integrations.xsoverlay.wrist_key = Some(nyamote_bridge::wrist::new_key());
    }
    let old_ps = &old.adult.pishock.shockers;
    integrations.adult.pishock.shockers.retain(|id, _| old_ps.contains_key(id));
    for (id, p) in integrations.adult.pishock.shockers.iter_mut() {
        p.code = old_ps[id].code.clone();
    }
    if integrations.steamvr.enabled != old.steamvr.enabled {
        let exe = nyamote_bridge::platform::launch_path().map_err(|e| e.to_string())?;
        let vrpath = steamvr::default_vrpath().ok_or("SteamVR is not installed")?;
        steamvr::set_registered(integrations.steamvr.enabled, &exe, &state.data_dir, &vrpath)
            .map_err(|e| format!("SteamVR: {e:#}"))?;
    }
    // Each action gets its number here, so the window knows it.
    integrations.streaming.clean();
    apply_integrations(&state, &mut s, integrations)
}

/// The Streaming page: start, stop, try something.
#[tauri::command]
fn stream(state: State<'_, App>, cmd: nyamote_bridge::engine::stream::StreamCmd) {
    state.bridge.send(Command::Stream(cmd));
}

/// Sign in to `twitch` or `joystick`, or forget the sign-in.
#[tauri::command]
fn stream_connect(state: State<'_, App>, service: String, on: bool) {
    state.bridge.send(if on { Command::StreamConnect(service) } else { Command::StreamDisconnect(service) });
}

/// Open the page where the wearer allows it. The address is the bridge's, never the window's.
#[tauri::command]
fn stream_sign_in(state: State<'_, App>, service: String) -> CmdResult<()> {
    use nyamote_bridge::engine::stream::LinkState;
    let status = state.bridge.status();
    let link = status.integrations.show.links.iter().find(|l| l.service == service).map(|l| &l.state);
    let Some(LinkState::Code { url, .. } | LinkState::Browser { url }) = link else { return Err("Press Connect first.".into()) };
    if !url.starts_with("https://www.twitch.tv/") && !url.starts_with("https://joystick.tv/") {
        return Err("This is not their page.".into());
    }
    open_link(url)
}

/// Streamer.bot's password. It never goes back to the window.
#[tauri::command]
fn set_bot_password(state: State<'_, App>, password: String) -> CmdResult<()> {
    if password.len() > 200 || password.chars().any(char::is_control) {
        return Err("That does not look like a password.".into());
    }
    state.bridge.send(Command::BotPassword(Some(password)));
    Ok(())
}

/// The secret addresses of the widgets and for other tools, to copy. `fresh` makes new ones, and the old ones stop working.
#[tauri::command]
async fn stream_addresses(state: State<'_, App>, fresh: bool) -> CmdResult<nyamote_bridge::runtime::StreamAddresses> {
    state.bridge.stream_addresses(fresh).await.ok_or_else(|| "The bridge is closing.".into())
}

/// Keep a sound for the alerts. `data` is the file in base64; only MP3, OGG and WAV are taken.
#[tauri::command]
fn add_sound(state: State<'_, App>, name: String, data: String) -> CmdResult<IntegrationSettings> {
    let mut s = state.settings.lock().unwrap();
    let mut i = s.integrations.clone();
    if i.streaming.sounds.len() >= nyamote_bridge::stream::MAX_SOUNDS {
        return Err("Remove a sound first.".into());
    }
    let id = nyamote_bridge::overlay::keep_sound(&state.data_dir.join("sounds"), &data)?;
    if !i.streaming.sounds.iter().any(|x| x.id == id) {
        i.streaming.sounds.push(nyamote_bridge::stream::Sound { id, name });
        i.streaming.clean();
    }
    apply_integrations(&state, &mut s, i)
}

/// Look at a widget in the browser.
#[tauri::command]
async fn open_widget(state: State<'_, App>, query: String) -> CmdResult<()> {
    if !query.chars().all(|c| c.is_ascii_alphanumeric() || c == '=' || c == '&') {
        return Err("No such widget.".into());
    }
    let at = state.bridge.stream_addresses(false).await.ok_or("The bridge is closing.")?;
    open_link(&format!("{}?{query}", at.widgets))
}

/// Store (or with an empty string, forget) the OpenShock API token. It never goes back to the window.
#[tauri::command]
fn set_openshock_token(state: State<'_, App>, token: String) -> CmdResult<IntegrationSettings> {
    let mut s = state.settings.lock().unwrap();
    let mut i = s.integrations.clone();
    let token = token.trim().to_string();
    i.adult.openshock.token = (!token.is_empty()).then_some(token);
    apply_integrations(&state, &mut s, i)
}

/// Store (or with an empty string, forget) the Pulsoid token. It never goes back to the window.
#[tauri::command]
fn set_pulsoid_token(state: State<'_, App>, token: String) -> CmdResult<IntegrationSettings> {
    let token = token.trim().to_string();
    if token.len() > 200 || token.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("That does not look like a Pulsoid token.".into());
    }
    let mut s = state.settings.lock().unwrap();
    let mut i = s.integrations.clone();
    i.heart_rate.pulsoid_token = (!token.is_empty()).then_some(token);
    apply_integrations(&state, &mut s, i)
}

/// Store (or with an empty string, forget) the HypeRate API key. It never goes back to the window.
#[tauri::command]
fn set_hyperate_key(state: State<'_, App>, key: String) -> CmdResult<IntegrationSettings> {
    let key = key.trim().to_string();
    if key.len() > 300 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("That does not look like a HypeRate API key.".into());
    }
    let mut s = state.settings.lock().unwrap();
    let mut i = s.integrations.clone();
    i.heart_rate.hyperate_key = (!key.is_empty()).then_some(key);
    apply_integrations(&state, &mut s, i)
}

/// The address of the page for the wrist, to copy. `fresh` makes a new one, and the old one stops working.
#[tauri::command]
fn wrist_address(state: State<'_, App>, fresh: bool) -> CmdResult<String> {
    let mut s = state.settings.lock().unwrap();
    if fresh {
        let mut i = s.integrations.clone();
        i.xsoverlay.wrist_key = Some(nyamote_bridge::wrist::new_key());
        apply_integrations(&state, &mut s, i)?;
    }
    let key = s.integrations.xsoverlay.wrist_key.as_deref().filter(|_| s.integrations.xsoverlay.wrist);
    key.map(nyamote_bridge::wrist::address).ok_or_else(|| "Turn on the wrist page first.".into())
}

/// Open the page for the wrist in the browser.
#[tauri::command]
fn open_wrist(state: State<'_, App>) -> CmdResult<()> {
    open_link(&wrist_address(state, false)?)
}

/// Open HypeRate's page about API keys in the browser.
#[tauri::command]
fn open_hyperate_keys() -> CmdResult<()> {
    open_link(integrations::hyperate::KEY_PAGE)
}

/// Open Pulsoid's token page in the browser. The address is fixed; the window cannot pass one.
#[tauri::command]
fn open_pulsoid_keys() -> CmdResult<()> {
    open_link(integrations::pulsoid::TOKEN_PAGE)
}

/// Open the download of a newer bridge, if the server told of one. Only links to the releases repo.
#[tauri::command]
fn open_update(state: State<'_, App>) -> CmdResult<()> {
    let update = state.bridge.status().update.ok_or("No update is known.")?;
    if !update.url.starts_with(nyamote_bridge::engine::RELEASES_URL) {
        return Err("That download link is not from Nyamote's releases.".into());
    }
    open_link(&update.url)
}

/// Where a release says which files this PC needs, and their signatures.
fn update_manifest(version: &str) -> Option<String> {
    let ok = !version.is_empty() && version.len() <= 20 && version.chars().all(|c| c.is_ascii_digit() || c == '.');
    ok.then(|| format!("{}releases/download/v{version}/latest.json", nyamote_bridge::engine::RELEASES_URL))
}

/// Download the newer bridge the server told of, check that Nyamote signed it, and install it. The window
/// can't pass a version or an address. Emits `update-progress` with the percent. Nothing is stopped before
/// the download is whole and its signature fits.
#[tauri::command]
async fn install_update(app: AppHandle, state: State<'_, App>) -> CmdResult<()> {
    use tauri_plugin_updater::UpdaterExt;
    static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    struct Free;
    impl Drop for Free {
        fn drop(&mut self) {
            BUSY.store(false, std::sync::atomic::Ordering::SeqCst);
        }
    }
    if state.own_build {
        return Err("This is an own build. Build it again to update it.".into());
    }
    if BUSY.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return Err("The update is already on its way.".into());
    }
    let _free = Free;
    // An installed .deb belongs to the system's package manager.
    if cfg!(target_os = "linux") && std::env::var_os("APPIMAGE").is_none() {
        return Err("This one was not installed as an AppImage. Download the new version instead.".into());
    }
    let told = state.bridge.status().update.ok_or("No update is known.")?;
    let manifest = update_manifest(&told.version).and_then(|u| u.parse().ok()).ok_or("That version can't be installed from here.")?;
    let fail = |e: tauri_plugin_updater::Error| {
        tracing::warn!("update: {e}");
        format!("The update didn't work: {e}. You can download it instead.")
    };
    let updater = app.updater_builder().endpoints(vec![manifest]).map_err(fail)?.build().map_err(fail)?;
    let update = updater.check().await.map_err(fail)?.ok_or("There is no newer version for this PC.")?;
    if update.version != told.version || !update.download_url.as_str().starts_with(nyamote_bridge::engine::RELEASES_URL) {
        return Err("That update is not from Nyamote's releases.".into());
    }
    let (mut got, mut last, handle) = (0u64, u64::MAX, app.clone());
    let bytes = update
        .download(
            move |chunk, total| {
                got += chunk as u64;
                let percent = total.map_or(0, |t| (got * 100 / t.max(1)).min(100));
                if percent != last {
                    last = percent;
                    let _ = handle.emit("update-progress", percent);
                }
            },
            || {},
        )
        .await
        .map_err(fail)?;
    // Let go of the avatar, the toys and the server first. On Windows the installer takes over from here
    // and starts the new version.
    state.bridge.shutdown().await;
    if let Err(e) = update.install(bytes) {
        tracing::error!("update: {e}");
    }
    app.restart()
}

/// The public releases repo, which also holds the bridge's source.
#[tauri::command]
fn open_source() -> CmdResult<()> {
    open_link(nyamote_bridge::engine::RELEASES_URL)
}

fn open_link(url: &str) -> CmdResult<()> {
    nyamote_bridge::platform::open_url(url).map_err(|e| format!("Could not open the browser: {e}"))
}

/// Store (or with an empty string, forget) the PiShock API key. It never goes back to the window.
#[tauri::command]
fn set_pishock_key(state: State<'_, App>, apikey: String) -> CmdResult<IntegrationSettings> {
    let mut s = state.settings.lock().unwrap();
    let mut i = s.integrations.clone();
    let apikey = apikey.trim().to_string();
    i.adult.pishock.apikey = (!apikey.is_empty()).then_some(apikey);
    apply_integrations(&state, &mut s, i)
}

/// Store (or with an empty string, forget) the Chaster token or the Emlalock API key. It never goes back
/// to the window.
#[tauri::command]
fn set_lock_key(state: State<'_, App>, service: integrations::locks::LockService, key: String) -> CmdResult<IntegrationSettings> {
    let key = key.trim().to_string();
    if key.len() > 4096 || key.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(format!("That does not look like a key from {}.", service.name()));
    }
    let key = (!key.is_empty()).then_some(key);
    let mut s = state.settings.lock().unwrap();
    let mut i = s.integrations.clone();
    match service {
        integrations::locks::LockService::Chaster => i.adult.chaster.token = key,
        integrations::locks::LockService::Emlalock => i.adult.emlalock.apikey = key,
    }
    apply_integrations(&state, &mut s, i)
}

/// Open the page where the wearer gets that key. The addresses are fixed; the window cannot pass one.
#[tauri::command]
fn open_lock_keys(service: integrations::locks::LockService) -> CmdResult<()> {
    open_link(match service {
        integrations::locks::LockService::Chaster => integrations::locks::CHASTER_TOKEN_PAGE,
        integrations::locks::LockService::Emlalock => integrations::locks::EMLALOCK_KEY_PAGE,
    })
}

/// The wearer opens their own Chaster lock. Only this window can ask for it: neither the server nor a
/// viewer has a message that ends here. It works with sharing off and in Safety mode too.
#[tauri::command]
async fn unlock_lock(state: State<'_, App>, id: String, emergency: bool) -> CmdResult<integrations::locks::Unlocked> {
    let token = state.settings.lock().unwrap().integrations.adult.chaster.token.clone().ok_or("There is no Chaster token.")?;
    let done = integrations::locks::Chaster::new(&token).unlock(&id, emergency).await.map_err(|e| e.to_string());
    state.bridge.send(Command::ReadLocks(integrations::locks::LockService::Chaster));
    done
}

/// The wearer's locks on Chaster.
#[tauri::command]
fn open_chaster_locks() -> CmdResult<()> {
    open_link(integrations::locks::CHASTER_LOCKS_PAGE)
}

/// Add a PiShock shocker by its share code. The code never goes back to the window; the shocker
/// starts hidden from panels, like every new shocker.
#[tauri::command]
fn add_pishock_shocker(state: State<'_, App>, code: String, name: String) -> CmdResult<IntegrationSettings> {
    let code = code.trim().to_string();
    if code.is_empty() || code.len() > 64 || !code.chars().all(|c| c.is_ascii_alphanumeric()) {
        return Err("That does not look like a PiShock share code.".into());
    }
    let mut s = state.settings.lock().unwrap();
    let mut i = s.integrations.clone();
    if i.adult.pishock.shockers.len() >= 16 {
        return Err("At most 16 PiShock shockers.".into());
    }
    let id = (1..).map(|n: u32| n.to_string()).find(|n| !i.adult.pishock.shockers.contains_key(n)).unwrap_or_default();
    let name: String = name.trim().chars().take(40).collect();
    let caps = integrations::ShockerCaps { name: if name.is_empty() { format!("PiShock {id}") } else { name }, ..Default::default() };
    i.adult.pishock.shockers.insert(id, integrations::PiShocker { code: Some(code), caps });
    apply_integrations(&state, &mut s, i)
}

fn apply_integrations(state: &App, s: &mut Settings, i: IntegrationSettings) -> CmdResult<IntegrationSettings> {
    s.integrations = i.clone();
    s.save(&state.data_dir).map_err(|e| format!("Could not save settings: {e}"))?;
    state.bridge.send(Command::SetIntegrations(Box::new(i)));
    Ok(s.integrations.redacted())
}

#[tauri::command]
async fn pair_device(state: State<'_, App>, server: String, code: String) -> CmdResult<String> {
    let server = pair::normalize_url(&server).map_err(|e| e.to_string())?;
    let paired = pair::pair(&server, &code, &pair::device_name()).await.map_err(|e| e.to_string())?;
    {
        let mut s = state.settings.lock().unwrap();
        s.server_url = Some(server.clone());
        s.token = Some(paired.token.clone());
        s.user = Some(paired.user.clone());
        s.save(&state.data_dir).map_err(|e| format!("Could not save settings: {e}"))?;
    }
    state.bridge.send(Command::Connect { server_url: Some(server), token: Some(paired.token) });
    Ok(paired.user)
}

#[tauri::command]
fn unpair(state: State<'_, App>) -> CmdResult<()> {
    {
        let mut s = state.settings.lock().unwrap();
        s.token = None;
        s.user = None;
        s.save(&state.data_dir).map_err(|e| format!("Could not save settings: {e}"))?;
    }
    state.bridge.send(Command::Connect { server_url: None, token: None });
    Ok(())
}

#[tauri::command]
fn set_sharing(state: State<'_, App>, on: bool) {
    state.bridge.send(Command::SetSharing(on));
}

#[tauri::command]
fn set_safe_mode(state: State<'_, App>, on: bool) -> CmdResult<()> {
    state.bridge.send(Command::SetSafeMode(on));
    let mut s = state.settings.lock().unwrap();
    s.safe_mode = on;
    s.save(&state.data_dir).map_err(|e| format!("Could not save settings: {e}"))
}

/// One of the avatar's safety locks, on or off.
#[tauri::command]
fn set_safety(state: State<'_, App>, n: u8, on: bool) {
    state.bridge.send(Command::SetSafety { n, on });
}

/// Console lines after `since`, oldest first.
#[tauri::command]
fn console(state: State<'_, App>, since: u64) -> Vec<nyamote_bridge::console::Line> {
    state.bridge.console.since(since)
}

#[tauri::command]
fn clear_console(state: State<'_, App>) {
    state.bridge.console.clear();
}

#[tauri::command]
fn set_start_in_tray(state: State<'_, App>, on: bool) -> CmdResult<bool> {
    let mut s = state.settings.lock().unwrap();
    s.start_in_tray = on;
    s.save(&state.data_dir).map_err(|e| format!("Could not save settings: {e}"))?;
    Ok(on)
}

#[tauri::command]
fn set_quit_on_close(state: State<'_, App>, on: bool) -> CmdResult<bool> {
    let mut s = state.settings.lock().unwrap();
    s.quit_on_close = on;
    s.save(&state.data_dir).map_err(|e| format!("Could not save settings: {e}"))?;
    Ok(on)
}

#[tauri::command]
fn answer_ask(state: State<'_, App>, viewer: u64, admit: bool, always: Option<bool>) {
    state.bridge.send(Command::AnswerAsk { viewer, admit, always: always.unwrap_or(false) });
}

#[tauri::command]
fn use_look(state: State<'_, App>, look: i64) {
    state.bridge.send(Command::UseLook(look));
}

#[tauri::command]
fn kick(state: State<'_, App>, viewer: u64, block: bool, minutes: Option<u32>) {
    state.bridge.send(Command::Kick { viewer, block, minutes });
}

#[tauri::command]
fn refetch(state: State<'_, App>) {
    state.bridge.send(Command::Refetch);
}

#[tauri::command]
fn dismiss_notices(state: State<'_, App>) {
    state.bridge.send(Command::DismissNotices);
}

#[tauri::command]
fn set_autostart(app: AppHandle, on: bool) -> CmdResult<bool> {
    let auto = app.autolaunch();
    let r = if on { auto.enable() } else { auto.disable() };
    r.map_err(|e| format!("Could not change start with Windows: {e}"))?;
    Ok(auto.is_enabled().unwrap_or(on))
}

/// The paired server and token, for the bug report calls.
fn server_login(state: &State<'_, App>) -> CmdResult<(String, String)> {
    let s = state.settings.lock().unwrap();
    match (s.server_url.clone(), s.token.clone()) {
        (Some(url), Some(token)) => Ok((url, token)),
        _ => Err("Pair this PC first.".into()),
    }
}

#[tauri::command]
async fn list_reports(state: State<'_, App>) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    reports::list(&url, &token).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_report(state: State<'_, App>, id: i64) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    reports::get(&url, &token, id).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn file_report(state: State<'_, App>, title: String, body: String) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    reports::file(&url, &token, &title, &body, env!("CARGO_PKG_VERSION")).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn reply_report(state: State<'_, App>, id: i64, body: String) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    reports::reply(&url, &token, id, &body).await.map_err(|e| e.to_string())
}

/// The worn avatar's parameters, for the Integrations page's picker. Nothing is asked of the server.
#[tauri::command]
async fn avatar_params(state: State<'_, App>) -> CmdResult<Vec<nyamote_bridge::engine::PickParam>> {
    Ok(state.bridge.pick_params().await)
}

/// The avatars the website knows, for the lists that ask for one.
#[tauri::command]
async fn site_avatars(state: State<'_, App>) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    reports::avatars(&url, &token).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn list_blocked(state: State<'_, App>) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    let list = reports::blocked(&url, &token).await.map_err(|e| e.to_string())?;
    // The window lists the ones on the avatar worn now, from the status.
    let names = list.as_array().map_or_else(Vec::new, |a| {
        a.iter().filter_map(|p| p.get("name")?.as_str().map(str::to_owned)).collect()
    });
    state.bridge.send(Command::AccountBlocked(names));
    Ok(list)
}

#[tauri::command]
async fn ask_param_review(state: State<'_, App>, name: String) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    reports::ask_review(&url, &token, &name).await.map_err(|e| e.to_string())
}

#[tauri::command]
fn record_start(state: State<'_, App>) {
    state.bridge.send(Command::RecordStart);
}

#[tauri::command]
fn record_stop(state: State<'_, App>) {
    state.bridge.send(Command::RecordStop);
}

#[tauri::command]
fn record_discard(state: State<'_, App>) {
    state.bridge.send(Command::RecordDiscard);
}

/// Start, pause, stop or change the pregnancy, or press the companion app's buttons.
#[tauri::command]
fn pregnancy(state: State<'_, App>, cmd: nyamote_bridge::engine::PregCmd) {
    state.bridge.send(Command::Pregnancy(cmd));
}

/// "Does everything work?" for the Pregnancy page.
#[tauri::command]
async fn preg_check(state: State<'_, App>) -> CmdResult<Vec<nyamote_bridge::engine::Check>> {
    state.bridge.preg_check().await.ok_or_else(|| "The bridge is closing.".to_owned())
}

/// The journal, the names and the achievements, for the Pregnancy page. Nothing is asked of the server.
#[tauri::command]
async fn preg_book(state: State<'_, App>) -> CmdResult<nyamote_bridge::engine::PregBook> {
    state.bridge.preg_book().await.ok_or_else(|| "The bridge is closing.".to_owned())
}

/// Save a card the window drew to `Pictures/Nyamote`. Returns where it is.
#[tauri::command]
fn save_card(app: AppHandle, png: String) -> CmdResult<String> {
    let dir = app.path().picture_dir().map_err(|e| format!("There is no Pictures folder: {e}"))?.join("Nyamote");
    nyamote_bridge::platform::save_png(&dir, "pregnancy", &png).map(|p| p.display().to_string()).map_err(|e| format!("Could not save the picture: {e}"))
}

#[tauri::command]
fn reset_counter(state: State<'_, App>, kind: nyamote_bridge::CounterKind) {
    state.bridge.send(Command::ResetCounter(kind));
}

#[tauri::command]
fn vest_test(state: State<'_, App>) {
    state.bridge.send(Command::VestTest);
}

/// The SPS stats for the Stats page. Nothing is asked of the server.
#[tauri::command]
async fn sps_stats(state: State<'_, App>) -> CmdResult<nyamote_bridge::spstats::View> {
    state.bridge.sps_view().await.ok_or_else(|| "The bridge is closing.".to_owned())
}

/// The copy of the stats on the website, on or off.
#[tauri::command]
fn set_sync(state: State<'_, App>, on: bool) {
    state.bridge.send(Command::Sync(SyncCmd::Set(on)));
}

/// Both have stats and never met: the wearer picks which ones stay.
#[tauri::command]
fn pick_sync(state: State<'_, App>, website: bool) {
    state.bridge.send(Command::Sync(SyncCmd::Pick(if website { Pick::Site } else { Pick::Pc })));
}

/// The avatars worn before, for the Body page. Nothing is asked of the server.
#[tauri::command]
async fn bodies(state: State<'_, App>) -> CmdResult<Vec<nyamote_bridge::engine::SeenBody>> {
    state.bridge.bodies().await.ok_or_else(|| "The bridge is closing.".to_owned())
}

#[tauri::command]
fn forget_body(state: State<'_, App>, id: String) {
    state.bridge.send(Command::ForgetBody(id));
}

/// The avatars in 3D that our Unity package put on this PC. They never leave it.
#[tauri::command(async)]
fn models(state: State<'_, App>) -> Vec<nyamote_bridge::models::Info> {
    nyamote_bridge::models::list(&state.data_dir.join("models"))
}

#[tauri::command(async)]
fn model(state: State<'_, App>, id: String) -> CmdResult<tauri::ipc::Response> {
    nyamote_bridge::models::read(&state.data_dir.join("models"), &id).map(tauri::ipc::Response::new)
}

#[tauri::command(async)]
fn remove_model(state: State<'_, App>, id: String) -> CmdResult<()> {
    nyamote_bridge::models::remove(&state.data_dir.join("models"), &id)
}

/// Show a notification in XSOverlay.
#[tauri::command]
fn test_overlay(state: State<'_, App>) {
    state.bridge.send(Command::TestOverlay);
}

/// The wearer pressed Download on the Speech recognition page.
#[tauri::command]
fn download_speech(state: State<'_, App>, lang: nyamote_bridge::speech::Lang) {
    state.bridge.send(Command::DownloadSpeech(lang));
}

/// The same for the better recogniser.
#[tauri::command]
fn download_better(state: State<'_, App>) {
    state.bridge.send(Command::DownloadBetter);
}

/// The microphones to pick from.
#[tauri::command]
async fn microphones() -> Vec<nyamote_bridge::speech::Mic> {
    nyamote_bridge::speech::microphones()
}

/// "Teach it": more ways to spell a phrase.
#[tauri::command]
fn teach(state: State<'_, App>, cmd: nyamote_bridge::engine::TeachCmd) {
    state.bridge.send(Command::Teach(cmd));
}

/// The Height integration's Bigger and Smaller buttons.
#[tauri::command]
fn resize(state: State<'_, App>, way: nyamote_bridge::speech::size::Way) {
    state.bridge.send(Command::Size(way));
}

#[tauri::command]
fn vore(state: State<'_, App>, cmd: nyamote_bridge::engine::VoreCmd) {
    state.bridge.send(Command::Vore(cmd));
}

/// Meeting another wearer in game: sharing the panel and partnering up.
#[tauri::command]
fn meet(state: State<'_, App>, cmd: nyamote_bridge::engine::meet::MeetCmd) {
    state.bridge.send(Command::Meet(cmd));
}

/// Someone's panel on the wearer's own server, with the pass in the part of a link that browsers don't send.
fn open_shared(state: &App, slug: &str, pass: &str) {
    let server = state.settings.lock().unwrap().server_url.clone();
    if let Some(server) = server.filter(|_| nyamote_bridge::engine::meet::plain(slug) && nyamote_bridge::engine::meet::plain(pass)) {
        if let Err(e) = open_link(&format!("{}/p/{slug}#pass={pass}", server.trim_end_matches('/'))) {
            tracing::warn!("{e}");
        }
    }
}

#[tauri::command]
fn kink(state: State<'_, App>, cmd: nyamote_bridge::engine::KinkCmd) {
    state.bridge.send(Command::Kink(cmd));
}

/// The history and totals for the Vore page. Nothing is asked of the server.
#[tauri::command]
async fn vore_book(state: State<'_, App>) -> CmdResult<nyamote_bridge::engine::VoreBook> {
    state.bridge.vore_book().await.ok_or_else(|| "The bridge is closing.".to_owned())
}

#[tauri::command]
fn reset_sps(state: State<'_, App>) {
    state.bridge.send(Command::ResetSps);
}

#[tauri::command]
async fn record_targets(state: State<'_, App>, avatar: String) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    reports::record_targets(&url, &token, &avatar).await.map_err(|e| e.to_string())
}

#[tauri::command]
async fn record_add(state: State<'_, App>, body: serde_json::Value) -> CmdResult<serde_json::Value> {
    let (url, token) = server_login(&state)?;
    reports::record_add(&url, &token, body).await.map_err(|e| e.to_string())
}

/// Open a panel in the dashboard, on the paired server only.
#[tauri::command]
fn open_panel(state: State<'_, App>, id: i64) -> CmdResult<()> {
    let (url, _) = server_login(&state)?;
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("The paired server address is not a web address.".into());
    }
    let link = format!("{}/panels/{id}", url.trim_end_matches('/'));
    open_link(&link)
}

/// The licences file among the window's own files. The window shows it as text, not as a page in a frame.
#[tauri::command]
fn licenses(app: AppHandle) -> CmdResult<String> {
    let file = app.asset_resolver().get("licenses.txt".into()).ok_or("The licences are missing.")?;
    Ok(String::from_utf8_lossy(&file.bytes).into_owned())
}

/// The window opens at 1200 × 880 so every page fits without scrolling; on a smaller screen it is made to fit.
fn fit_window(app: &AppHandle) {
    let Some(w) = app.get_webview_window("main") else { return };
    let Ok(Some(m)) = w.current_monitor() else { return };
    let scale = m.scale_factor();
    let screen = m.size().to_logical::<f64>(scale);
    let (width, height) = (1200f64.min(screen.width * 0.92), 880f64.min(screen.height * 0.88));
    let _ = w.set_size(tauri::LogicalSize::new(width, height));
    let _ = w.center();
}

/// Ask the web view to let go of the memory it can spare while the window is in the tray.
fn save_memory(w: &tauri::WebviewWindow, on: bool) {
    #[cfg(windows)]
    let _ = w.with_webview(move |view| {
        use webview2_com::Microsoft::Web::WebView2::Win32::{
            ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
        };
        use windows_core::Interface;
        let level = if on { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL };
        // An older WebView2 doesn't know this; then nothing changes.
        if let Ok(v) = unsafe { view.controller().CoreWebView2() }.and_then(|v| v.cast::<ICoreWebView2_19>()) {
            let _ = unsafe { v.SetMemoryUsageTargetLevel(level) };
        }
    });
    #[cfg(not(windows))]
    let _ = (w, on);
}

fn show_window(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        save_memory(&w, false);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        // It heard nothing while it was in the tray.
        if let Some(state) = app.try_state::<App>() {
            let _ = app.emit("status", state.bridge.status());
        }
    }
}

/// Tells the server sharing stopped (closing the bridge stops sharing), then exits.
fn shutdown_and_exit(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<App>();
        state.bridge.shutdown().await;
        app.exit(0);
    });
}

fn tray_label(status: &Status) -> &'static str {
    if status.sharing {
        "Stop sharing"
    } else {
        "Start sharing"
    }
}

fn tray_tooltip(status: &Status) -> String {
    let link = match status.link {
        Link::Unpaired => "not paired",
        Link::Connecting => "connecting",
        Link::Connected => "online",
        Link::Rejected => "pair again",
        Link::Maintenance => "server maintenance",
        Link::Suspended => "suspended",
    };
    let sharing = if status.sharing { "sharing" } else { "stopped" };
    format!("Nyamote: {link}, {sharing}")
}

pub fn run(context: tauri::Context, extra: Extra) {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info,nyamote_bridge=info".into()),
        )
        .init();

    let own_build = extra.own_build;
    let mut builder = tauri::Builder::default();
    if let Some(plugin) = extra.plugin {
        builder = builder.plugin(plugin);
    }
    let app = builder
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| show_window(app)))
        .plugin(tauri_plugin_autostart::init(MacosLauncher::LaunchAgent, Some(vec![MINIMIZED])))
        .plugin(tauri_plugin_updater::Builder::new().build())
        .setup(move |app| {
            let data_dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&data_dir)?;
            let settings = Settings::load(&data_dir);
            let opts = Options {
                app_version: env!("CARGO_PKG_VERSION").into(),
                server_url: settings.server_url.clone(),
                token: settings.token.clone(),
                safe_mode: settings.safe_mode,
                integrations: settings.integrations.clone(),
                pregnancy_file: Some(data_dir.join("pregnancy.json")),
                locks_file: Some(data_dir.join("locks.json")),
                sps_file: Some(data_dir.join("sps-stats.json")),
                vore_file: Some(data_dir.join("vore.json")),
                kink_file: Some(data_dir.join("kinks.json")),
                close_file: Some(data_dir.join("close.json")),
                bodies_file: Some(data_dir.join("bodies.json")),
                last_file: Some(data_dir.join("last-avatar.json")),
                voice_file: Some(data_dir.join("voice.json")),
                stream_file: Some(data_dir.join("stream.json")),
                streams_file: Some(data_dir.join("past-streams.json")),
                sounds_dir: Some(data_dir.join("sounds")),
                sync_file: Some(data_dir.join("sync.json")),
                speech_dir: Some(data_dir.join("speech")),
                ..Options::default()
            };
            let bridge = tauri::async_runtime::block_on(start(opts))?;

            let open = MenuItem::with_id(app, "open", "Open Nyamote", true, None::<&str>)?;
            let toggle = MenuItem::with_id(app, "toggle", tray_label(&bridge.status()), true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?;
            let sep = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&open, &toggle, &sep, &quit])?;
            let mut tray = TrayIconBuilder::with_id("main")
                .tooltip(tray_tooltip(&bridge.status()))
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => show_window(app),
                    "toggle" => {
                        let state = app.state::<App>();
                        let sharing = state.bridge.status().sharing;
                        state.bridge.send(Command::SetSharing(!sharing));
                    }
                    "quit" => shutdown_and_exit(app.clone()),
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                        show_window(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tray = tray.icon(icon.clone());
            }
            tray.build(app)?;

            // Status and events to the window and the tray.
            let mut watch = bridge.watch_status();
            let mut events = bridge.events();
            let handle = app.handle().clone();
            let toggle_item = toggle;
            tauri::async_runtime::spawn(async move {
                let mut shown = (String::new(), "");
                loop {
                    let status = watch.borrow_and_update().clone();
                    let now = (tray_tooltip(&status), tray_label(&status));
                    if now != shown {
                        let _ = toggle_item.set_text(now.1);
                        if let Some(tray) = handle.tray_by_id("main") {
                            let _ = tray.set_tooltip(Some(&now.0));
                        }
                        shown = now;
                    }
                    // In the tray there is nothing to draw; `show_window` sends the newest one.
                    if handle.get_webview_window("main").is_some_and(|w| w.is_visible().unwrap_or(true)) {
                        let _ = handle.emit("status", &status);
                    }
                    tokio::time::sleep(WINDOW_EVERY).await;
                    if watch.changed().await.is_err() {
                        break;
                    }
                }
            });
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                use tokio::sync::broadcast::error::RecvError;
                loop {
                    match events.recv().await {
                        Ok(ev) => {
                            if matches!(ev, UiEvent::Ask { .. } | UiEvent::Came | UiEvent::VoreAsk { .. } | UiEvent::Meet { name: Some(_), .. }) {
                                show_window(&handle);
                            }
                            if let UiEvent::OpenPanel { slug, pass } = &ev {
                                open_shared(&handle.state::<App>(), slug, pass);
                                continue;
                            }
                            if matches!(ev, UiEvent::Safeword) {
                                let app = handle.state::<App>();
                                let mut s = app.settings.lock().unwrap();
                                s.safe_mode = true;
                                if let Err(e) = s.save(&app.data_dir) {
                                    tracing::warn!("saving the settings: {e:#}");
                                }
                                continue;
                            }
                            let _ = handle.emit("bridge-event", &ev);
                        }
                        Err(RecvError::Lagged(_)) => continue,
                        Err(RecvError::Closed) => break,
                    }
                }
            });

            let start_in_tray = settings.start_in_tray;
            app.manage(App { own_build, data_dir, settings: Mutex::new(settings), bridge });

            fit_window(app.handle());
            // Starting with Windows and starting in the tray are separate settings.
            if !start_in_tray {
                show_window(app.handle());
            } else if let Some(w) = app.get_webview_window("main") {
                save_memory(&w, true);
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            // Closing the window keeps the bridge running in the tray (Quit in the tray ends it), unless the
            // wearer chose to quit on close in Settings.
            if let WindowEvent::CloseRequested { api, .. } = event {
                api.prevent_close();
                let _ = window.hide();
                let app = window.app_handle();
                if let Some(w) = app.get_webview_window("main") {
                    save_memory(&w, true);
                }
                if app.state::<App>().settings.lock().unwrap().quit_on_close {
                    shutdown_and_exit(app.clone());
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            snapshot,
            pair_device,
            unpair,
            set_sharing,
            set_safe_mode,
            answer_ask,
            kick,
            use_look,
            refetch,
            record_start,
            record_stop,
            record_discard,
            reset_counter,
            vest_test,
            preg_book,
            preg_check,
            save_card,
            sps_stats,
            bodies,
            forget_body,
            models,
            model,
            remove_model,
            reset_sps,
            vore,
            kink,
            meet,
            vore_book,
            download_speech,
            download_better,
            microphones,
            teach,
            resize,
            test_overlay,
            pregnancy,
            record_targets,
            record_add,
            open_panel,
            dismiss_notices,
            set_autostart,
            set_start_in_tray,
            set_quit_on_close,
            set_sync,
            pick_sync,
            set_safety,
            console,
            clear_console,
            set_integrations,
            stream,
            stream_connect,
            stream_sign_in,
            set_bot_password,
            stream_addresses,
            add_sound,
            open_widget,
            set_openshock_token,
            set_pishock_key,
            set_lock_key,
            open_lock_keys,
            unlock_lock,
            open_chaster_locks,
            set_pulsoid_token,
            open_pulsoid_keys,
            set_hyperate_key,
            wrist_address,
            open_wrist,
            open_hyperate_keys,
            open_update,
            install_update,
            add_pishock_shocker,
            list_reports,
            get_report,
            file_report,
            reply_report,
            avatar_params,
            site_avatars,
            list_blocked,
            open_source,
            ask_param_review,
            licenses
        ])
        .build(context)
        .expect("could not start the Nyamote bridge");

    app.run(|_app, event| {
        if let RunEvent::ExitRequested { code: None, api, .. } = event {
            // The last window closed some other way: stay in the tray.
            api.prevent_exit();
        }
    });
}
