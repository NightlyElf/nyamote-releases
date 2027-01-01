//! The running bridge: sockets, timers and tasks around the [`Engine`]. Start it with [`start`] and
//! steer it through the returned [`Handle`]; the desktop window, the tray and the headless example all
//! use the same handle.

use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use nyamote_protocol::bridge::{BridgeMsg, StopReason, ViewerId};
use nyamote_protocol::oscquery::AvatarDesc;
use nyamote_protocol::osc::VRCHAT_IN_PORT;
use nyamote_protocol::Value;
use tokio::net::UdpSocket;
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::console::Console;
use crate::engine::{Action, Engine, Link, OscOut, PickParam, Status, StreamSide, UiEvent, Vrc};
use crate::overlay::Keys;
use crate::stream::StreamSettings;
use crate::integrations::openshock::ShockCmd;
use crate::integrations::running::Running;
use crate::integrations::stream::{Accounts, Hosts, Streams};
use crate::integrations::{Event, IntegrationSettings};
use crate::speech::size::Way;
use crate::speech::{Lang, Pack, SpeechEvent};
use crate::link::{self, LinkEvent};
use crate::oscquery_host;
use crate::sync::{self, Sync, SyncCmd};
use crate::vrclog;
use crate::vrchat::{self, Found, OscIn};

/// Deltas are coalesced and sent this often.
pub const FLUSH_EVERY: Duration = Duration::from_millis(50);
/// How often to look for VRChat again while it is not found.
const PROBE_EVERY: Duration = Duration::from_secs(5);
/// How often the pregnancy moves on: a kick lasts 1.5 seconds.
const PREGNANCY_EVERY: Duration = Duration::from_millis(500);

#[derive(Debug, Clone)]
pub struct Options {
    pub app_version: String,
    pub server_url: Option<String>,
    pub token: Option<String>,
    pub safe_mode: bool,
    /// Where VRChat listens for OSC.
    pub vrchat_osc: SocketAddr,
    /// Our OSC port (0 picks a free one; VRChat learns it from our OSCQuery service).
    pub osc_in_port: u16,
    /// Our OSCQuery HTTP port (0 picks a free one).
    pub oscquery_port: u16,
    /// Announce our services over mDNS so VRChat sends to us.
    pub advertise: bool,
    /// Look for VRChat's OSCQuery service over mDNS.
    pub discover: bool,
    /// A fixed VRChat OSCQuery address (tests, or when mDNS is blocked).
    pub vrchat_query: Option<SocketAddr>,
    /// VRChat's OSC config folder; `None` skips the file fallback.
    pub osc_dir: Option<PathBuf>,
    /// VRChat's log folder, watched for Safe Mode; `None` skips it.
    pub vrchat_log_dir: Option<PathBuf>,
    /// Where the pregnancy the bridge runs is kept; `None` keeps it only while the bridge runs.
    pub pregnancy_file: Option<PathBuf>,
    /// Where the time viewers added to locks is kept.
    pub locks_file: Option<PathBuf>,
    /// Where the SPS stats are kept.
    pub sps_file: Option<PathBuf>,
    /// Where vore keeps who is inside, and its history.
    pub vore_file: Option<PathBuf>,
    pub kink_file: Option<PathBuf>,
    pub close_file: Option<PathBuf>,
    /// Where what each avatar looked like is kept; `None` keeps it in memory only.
    pub bodies_file: Option<PathBuf>,
    /// Which avatar was worn last.
    pub last_file: Option<PathBuf>,
    /// Where what the wearer taught the speech recogniser is kept, as text.
    pub voice_file: Option<PathBuf>,
    /// What is known about the copy of the stats on the website.
    pub sync_file: Option<PathBuf>,
    /// Where the stream's sign-ins are kept, sealed.
    pub stream_file: Option<PathBuf>,
    /// Where what the last streams came to is kept.
    pub streams_file: Option<PathBuf>,
    /// Where the sounds for alerts are.
    pub sounds_dir: Option<PathBuf>,
    /// Where speech recognition keeps its language packs; `None` turns it off.
    pub speech_dir: Option<PathBuf>,
    /// The wearer's integrations (all off by default).
    pub integrations: IntegrationSettings,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            app_version: env!("CARGO_PKG_VERSION").into(),
            server_url: None,
            token: None,
            safe_mode: false,
            vrchat_osc: SocketAddr::from(([127, 0, 0, 1], VRCHAT_IN_PORT)),
            osc_in_port: 0,
            oscquery_port: 0,
            advertise: true,
            discover: true,
            vrchat_query: None,
            osc_dir: vrchat::default_osc_dir(),
            vrchat_log_dir: vrclog::default_log_dir(),
            pregnancy_file: None,
            locks_file: None,
            sps_file: None,
            vore_file: None,
            kink_file: None,
            close_file: None,
            bodies_file: None,
            last_file: None,
            voice_file: None,
            sync_file: None,
            stream_file: None,
            streams_file: None,
            sounds_dir: None,
            speech_dir: None,
            integrations: IntegrationSettings::default(),
        }
    }
}

/// What the wearer (or the shell) can ask for.
#[derive(Debug)]
pub enum Command {
    SetSharing(bool),
    SetSafeMode(bool),
    /// Turn safety trigger `n` (from 1) on or off.
    SetSafety { n: u8, on: bool },
    /// `always` lets them in without asking from now on.
    AnswerAsk { viewer: ViewerId, admit: bool, always: bool },
    Kick { viewer: ViewerId, block: bool, minutes: Option<u32> },
    /// Apply one of the wearer's looks.
    UseLook(i64),
    /// Use this server and token from now on; `None` disconnects (unpaired).
    Connect { server_url: Option<String>, token: Option<String> },
    /// Read the avatar again.
    Refetch,
    /// Go by these numbers instead of the server's, until `None` or the end of the program.
    TryTuning(Option<Box<nyamote_protocol::tuning::Tuning>>),
    DismissNotices,
    /// The account's noisy parameter names, as the server listed them.
    AccountBlocked(Vec<String>),
    /// List the worn avatar's parameters for the window's picker.
    PickParams(oneshot::Sender<Vec<PickParam>>),
    /// The Record page: start, stop (keep the list) or throw it away.
    RecordStart,
    RecordStop,
    RecordDiscard,
    /// Set a counter back to zero, here and on the server.
    ResetCounter(nyamote_protocol::prefabs::CounterKind),
    /// The wearer tries the vest.
    VestTest,
    /// Everything the Stats page shows.
    SpsView(oneshot::Sender<crate::spstats::View>),
    /// The avatars worn before, for the Body page.
    Bodies(oneshot::Sender<Vec<crate::engine::SeenBody>>),
    /// Forget what one of them looked like.
    ForgetBody(String),
    /// Throw the SPS stats away.
    ResetSps,
    /// The wearer eats someone, lets them out, or answers a viewer.
    Vore(crate::engine::VoreCmd),
    Kink(crate::engine::KinkCmd),
    /// Meeting another wearer in game.
    Meet(crate::engine::meet::MeetCmd),
    /// The history and totals for the Vore page.
    VoreBook(oneshot::Sender<crate::engine::VoreBook>),
    /// The wearer runs or changes their pregnancy.
    Pregnancy(crate::engine::PregCmd),
    /// The copy of the stats on the website.
    Sync(crate::sync::SyncCmd),
    /// Send a notification to XSOverlay, to see that it works.
    TestOverlay,
    /// The journal, the names and the rest of the pregnancy book, for the window.
    PregBook(oneshot::Sender<crate::engine::PregBook>),
    PregCheck(oneshot::Sender<Vec<crate::engine::Check>>),
    /// Download the speech recogniser and this language.
    DownloadSpeech(Lang),
    /// The better recogniser.
    DownloadBetter,
    /// "Teach it": a lesson, or forgetting one.
    Teach(crate::engine::TeachCmd),
    /// The wearer pressed Bigger or Smaller.
    Size(Way),
    /// The wearer starts, stops or tries the stream's actions.
    Stream(crate::engine::stream::StreamCmd),
    /// Sign in to `twitch` or `joystick`, or forget the sign-in.
    StreamConnect(String),
    StreamDisconnect(String),
    /// Streamer.bot's password.
    BotPassword(Option<String>),
    /// The addresses of the widgets and for other tools; `true` makes new ones.
    StreamAddresses(bool, oneshot::Sender<StreamAddresses>),
    /// Read the locks of a service again, after the wearer opened one.
    ReadLocks(crate::integrations::locks::LockService),
    /// Try things without anyone else (`engine/rehearse.rs`). Answers why nothing happens.
    Rehearse(crate::engine::RehearseCmd, oneshot::Sender<Result<(), &'static str>>),
    /// The wearer changed the Integrations page.
    SetIntegrations(Box<IntegrationSettings>),
    /// Tell the server sharing stopped, release everything, then end.
    Shutdown(oneshot::Sender<()>),
}

/// What OscGoesBrrr hears the kicks as: the wearer picks this name there.
const OGB_PARAM: &str = "Nyamote/Belly";

fn unix_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct StreamAddresses {
    pub widgets: String,
    pub inbox: String,
}

/// The ports in use, for the window's settings page.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Ports {
    pub osc_in: u16,
    pub oscquery: u16,
    pub service: String,
}

#[derive(Clone)]
pub struct Handle {
    cmd: mpsc::UnboundedSender<Command>,
    status: watch::Receiver<Status>,
    events: broadcast::Sender<UiEvent>,
    pub ports: Ports,
    /// What went between the bridge and the server, for the Console page.
    pub console: Arc<Console>,
}

impl Handle {
    pub fn send(&self, cmd: Command) {
        let _ = self.cmd.send(cmd);
    }

    pub fn status(&self) -> Status {
        self.status.borrow().clone()
    }

    pub fn watch_status(&self) -> watch::Receiver<Status> {
        self.status.clone()
    }

    pub fn events(&self) -> broadcast::Receiver<UiEvent> {
        self.events.subscribe()
    }

    /// The worn avatar's parameters an integration may use.
    pub async fn pick_params(&self) -> Vec<PickParam> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::PickParams(tx));
        rx.await.unwrap_or_default()
    }

    /// The SPS stats, for the Stats page. Only a copy the wearer asks for leaves this PC ("Sync to the website").
    pub async fn sps_view(&self) -> Option<crate::spstats::View> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::SpsView(tx));
        rx.await.ok()
    }

    /// The secret addresses of the widgets, to copy.
    pub async fn stream_addresses(&self, fresh: bool) -> Option<StreamAddresses> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::StreamAddresses(fresh, tx));
        rx.await.ok()
    }

    /// The avatars worn before, for the Body page.
    pub async fn bodies(&self) -> Option<Vec<crate::engine::SeenBody>> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::Bodies(tx));
        rx.await.ok()
    }

    /// The history and totals for the Vore page.
    pub async fn vore_book(&self) -> Option<crate::engine::VoreBook> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::VoreBook(tx));
        rx.await.ok()
    }

    /// The pregnancy's journal, for the Pregnancy page.
    pub async fn preg_book(&self) -> Option<crate::engine::PregBook> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::PregBook(tx));
        rx.await.ok()
    }

    pub async fn rehearse(&self, cmd: crate::engine::RehearseCmd) -> Result<(), &'static str> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::Rehearse(cmd, tx));
        rx.await.unwrap_or(Err("The bridge is closing."))
    }

    /// Each part a pregnancy needs, and how it is.
    pub async fn preg_check(&self) -> Option<Vec<crate::engine::Check>> {
        let (tx, rx) = oneshot::channel();
        self.send(Command::PregCheck(tx));
        rx.await.ok()
    }

    /// Stop sharing (reason: app closing) and wait, briefly, for the server to hear it.
    pub async fn shutdown(&self) {
        let (tx, rx) = oneshot::channel();
        self.send(Command::Shutdown(tx));
        let _ = tokio::time::timeout(Duration::from_secs(4), rx).await;
    }
}

/// Bind the sockets, start the services and run the bridge in the background.
pub async fn start(opts: Options) -> Result<Handle> {
    let sock = UdpSocket::bind(("0.0.0.0", opts.osc_in_port)).await.context("OSC port")?;
    let osc_in = sock.local_addr()?.port();
    let service = oscquery_host::service_name();
    let query = oscquery_host::serve(service.clone(), opts.oscquery_port, osc_in).await?;

    let mdns = if opts.advertise || opts.discover {
        mdns_sd::ServiceDaemon::new().map_err(|e| tracing::warn!("mDNS unavailable: {e}")).ok()
    } else {
        None
    };
    let (found_tx, found_rx) = mpsc::unbounded_channel();
    if let Some(d) = &mdns {
        if opts.advertise {
            if let Err(e) = oscquery_host::advertise(d, &service, query.port(), osc_in) {
                tracing::warn!("could not announce over mDNS: {e}");
            }
        }
        if opts.discover {
            if let Err(e) = vrchat::browse_shock_button(d, found_tx.clone()) {
                tracing::warn!("could not look for the Shock Button app over mDNS: {e}");
            }
            if let Err(e) = vrchat::browse(d, found_tx) {
                tracing::warn!("could not look for VRChat over mDNS: {e}");
            }
        }
    }

    let mut engine = Engine::new(opts.app_version.clone(), opts.safe_mode);
    engine.set_link(Link::Unpaired, opts.server_url.clone());
    if let Some(f) = &opts.pregnancy_file {
        engine.set_pregnancy_book(crate::pregnancy::Book::load(f));
    }
    if let Some(f) = &opts.locks_file {
        engine.set_lock_added(crate::integrations::locks::load_added(f));
    }
    if let Some(f) = &opts.sps_file {
        engine.set_sps_book(crate::spstats::Book::load(f));
    }
    if let Some(f) = &opts.vore_file {
        engine.set_vore_book(crate::vore::Book::load(f));
    }
    if let Some(f) = &opts.kink_file {
        engine.set_kink_book(crate::kink::Book::load(f));
    }
    if let Some(f) = &opts.close_file {
        engine.set_close_book(crate::close::Book::load(f));
    }
    if let Some(f) = &opts.bodies_file {
        engine.set_seen(crate::seen::Book::load(f));
    }
    if let Some(f) = &opts.last_file {
        engine.set_last(crate::seen::LastAvatar::load(f));
    }
    if let Some(d) = &opts.sounds_dir {
        crate::overlay::tidy_sounds(d, &opts.integrations.streaming.sounds);
    }
    if let Some(f) = &opts.streams_file {
        engine.set_past_streams(crate::stream::PastBook::load(f));
    }
    if let Some(f) = &opts.voice_file {
        engine.set_voice_book(crate::speech::teach::Book::load(f));
    }
    let (status_tx, status_rx) = watch::channel(engine.status());
    let (events_tx, _) = broadcast::channel(32);
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let (internal_tx, internal_rx) = mpsc::unbounded_channel();
    let (integ_tx, integ_rx) = mpsc::unbounded_channel();
    let console = Arc::new(Console::default());

    let synced = [&opts.sps_file, &opts.vore_file, &opts.pregnancy_file, &opts.kink_file, &opts.close_file, &opts.bodies_file];
    let synced = sync::FILES.into_iter().zip(synced).filter_map(|(k, f)| Some((k, f.clone()?))).collect();

    let mut rt = Runtime {
        cmd: cmd_tx.downgrade(),
        wrist: None,
        sync: Sync::new(synced, opts.sync_file.clone()),
        account: None,
        console: console.clone(),
        engine,
        sock: Arc::new(sock),
        vrchat_osc: opts.vrchat_osc,
        fixed_query: opts.vrchat_query,
        query: opts.vrchat_query,
        osc_dir: opts.osc_dir.clone(),
        local_ips: local_ips(),
        link: None,
        link_tx: None,
        internal_tx,
        fetch_gen: 0,
        fetching: false,
        status_tx,
        events_tx: events_tx.clone(),
        mdns,
        streams: Streams::new(integ_tx.clone(), Hosts::default(), Accounts::load(opts.stream_file.clone())),
        stream_events: integ_tx.clone(),
        overlay: None,
        running: Running::new(integ_tx, opts.speech_dir.clone()),
        shock_button_port: None,
        vrc_log: None,
        ogb_port: None,
        haptics: Default::default(),
        pregnancy_file: opts.pregnancy_file.clone(),
        locks_file: opts.locks_file.clone(),
        sps_file: opts.sps_file.clone(),
        vore_file: opts.vore_file.clone(),
        kink_file: opts.kink_file.clone(),
        close_file: opts.close_file.clone(),
        bodies_file: opts.bodies_file.clone(),
        last_file: opts.last_file.clone(),
        voice_file: opts.voice_file.clone(),
        streams_file: opts.streams_file.clone(),
        sounds_dir: opts.sounds_dir.clone(),
        unpublished: false,
    };
    rt.set_integrations(opts.integrations);
    rt.connect(opts.server_url, opts.token);
    rt.start_fetch(None);
    let (safe_tx, safe_rx) = mpsc::unbounded_channel();
    if let Some(dir) = opts.vrchat_log_dir.clone() {
        rt.vrc_log = Some((dir.clone(), safe_tx.clone()));
        tokio::spawn(vrclog::watch(dir, safe_tx));
    }
    tokio::spawn(rt.run(cmd_rx, internal_rx, found_rx, safe_rx, integ_rx));

    Ok(Handle { cmd: cmd_tx, status: status_rx, events: events_tx, ports: Ports { osc_in, oscquery: query.port(), service }, console })
}

struct LinkTask {
    task: JoinHandle<()>,
    events: mpsc::UnboundedReceiver<LinkEvent>,
}

enum Internal {
    Synced { turn: u64, outcome: sync::Outcome },
    Fetched { gen: u64, fetched: Fetched },
    Ogb(Option<u16>),
}

struct Fetched {
    /// The OSCQuery service answered.
    query_ok: bool,
    requested: Option<String>,
    desc: Option<AvatarDesc>,
    vrc_user: Option<String>,
}

struct Runtime {
    /// For the page on the wrist, which steers the bridge like the window does.
    cmd: mpsc::WeakUnboundedSender<Command>,
    /// The secret it is served under, and the page while it is up.
    wrist: Option<(crate::wrist::Key, Option<JoinHandle<()>>)>,
    sync: Sync,
    /// The server and this PC's token.
    account: Option<(String, String)>,
    engine: Engine,
    console: Arc<Console>,
    sock: Arc<UdpSocket>,
    vrchat_osc: SocketAddr,
    fixed_query: Option<SocketAddr>,
    /// VRChat's OSCQuery service, when known.
    query: Option<SocketAddr>,
    osc_dir: Option<PathBuf>,
    local_ips: Vec<IpAddr>,
    link: Option<LinkTask>,
    link_tx: Option<mpsc::UnboundedSender<BridgeMsg>>,
    internal_tx: mpsc::UnboundedSender<Internal>,
    /// Only the newest avatar read counts.
    fetch_gen: u64,
    fetching: bool,
    status_tx: watch::Sender<Status>,
    events_tx: broadcast::Sender<UiEvent>,
    mdns: Option<mdns_sd::ServiceDaemon>,
    streams: Streams,
    stream_events: mpsc::UnboundedSender<Event>,
    /// The widgets' secrets, and the pages while they are up.
    overlay: Option<(Arc<std::sync::Mutex<Keys>>, Option<JoinHandle<()>>)>,
    running: Running,
    /// The VRC Shock Button app's OSC port on this PC, from mDNS.
    shock_button_port: Option<u16>,
    /// VRChat's log folder, and where its news goes.
    vrc_log: Option<(PathBuf, mpsc::UnboundedSender<vrclog::LogEvent>)>,
    /// OscGoesBrrr's OSC port on this PC.
    ogb_port: Option<u16>,
    haptics: crate::integrations::haptics::Haptics,
    pregnancy_file: Option<PathBuf>,
    locks_file: Option<PathBuf>,
    sps_file: Option<PathBuf>,
    vore_file: Option<PathBuf>,
    kink_file: Option<PathBuf>,
    close_file: Option<PathBuf>,
    bodies_file: Option<PathBuf>,
    last_file: Option<PathBuf>,
    voice_file: Option<PathBuf>,
    streams_file: Option<PathBuf>,
    sounds_dir: Option<PathBuf>,
    /// Values came in that the window doesn't have yet.
    unpublished: bool,
}

async fn next_link_event(link: &mut Option<LinkTask>) -> Option<LinkEvent> {
    match link {
        Some(l) => l.events.recv().await,
        None => std::future::pending().await,
    }
}

impl Runtime {
    async fn run(
        mut self,
        mut cmds: mpsc::UnboundedReceiver<Command>,
        mut internal: mpsc::UnboundedReceiver<Internal>,
        mut found: mpsc::UnboundedReceiver<Found>,
        mut vrc_log: mpsc::UnboundedReceiver<vrclog::LogEvent>,
        mut integ: mpsc::UnboundedReceiver<Event>,
    ) {
        let mut flush = tokio::time::interval(FLUSH_EVERY);
        flush.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut probe = tokio::time::interval(PROBE_EVERY);
        probe.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut preg = tokio::time::interval(PREGNANCY_EVERY);
        preg.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let sock = self.sock.clone();
        let mut buf = vec![0u8; 65_536];
        loop {
            tokio::select! {
                cmd = cmds.recv() => {
                    let Some(cmd) = cmd else { break };
                    if let Command::Shutdown(done) = cmd {
                        self.shutdown().await;
                        let _ = done.send(());
                        return;
                    }
                    self.command(cmd);
                }
                packet = sock.recv_from(&mut buf) => {
                    // Windows reports an ICMP "port unreachable" from an earlier send as an error here.
                    let Ok((n, from)) = packet else { continue };
                    if self.from_this_pc(from.ip()) {
                        self.osc(&buf[..n]);
                    }
                }
                ev = next_link_event(&mut self.link) => match ev {
                    Some(ev) => self.link_event(ev),
                    None => self.link = None,
                },
                Some(ev) = internal.recv() => match ev {
                    Internal::Fetched { gen, fetched } => {
                        if gen == self.fetch_gen {
                            self.fetching = false;
                            self.fetched(fetched);
                        }
                    }
                    Internal::Synced { turn, outcome } => {
                        if turn == self.sync.turn {
                            self.synced(outcome);
                        }
                        self.publish();
                    }
                    Internal::Ogb(port) => {
                        tracing::info!("OscGoesBrrr: {port:?}");
                        self.ogb_port = port;
                        self.engine.set_ogb(port.is_some());
                        self.publish();
                    }
                },
                Some(f) = found.recv() => self.found(f),
                Some(ev) = vrc_log.recv() => {
                    let actions = match ev {
                        vrclog::LogEvent::SafeMode(on) => self.engine.on_vrchat_safe_mode(on),
                        vrclog::LogEvent::Joined(i) => self.engine.on_instance(i),
                        other => {
                            self.engine.on_people(other);
                            Vec::new()
                        }
                    };
                    self.apply(actions);
                }
                _ = preg.tick() => {
                    let actions = self.engine.preg_tick(unix_ms() as i64);
                    if !actions.is_empty() {
                        self.apply(actions);
                    }
                }
                Some(ev) = integ.recv() => {
                    if let Event::Speech(SpeechEvent::Pack(lang, Pack::Ready, _)) = &ev {
                        if self.engine.speech_waits_for_pack(*lang) {
                            self.running.speech_ready();
                        }
                        self.running.size_ready(*lang);
                        self.running.caption_ready(*lang);
                    }
                    if let Event::Speech(SpeechEvent::Better(Pack::Ready, _)) = &ev {
                        self.running.better_ready();
                    }
                    let actions = self.engine.on_integration(ev, Instant::now());
                    self.apply(actions);
                }
                _ = flush.tick() => {
                    if let Some(a) = self.engine.flush() {
                        self.apply(vec![a]);
                    }
                    if let Some(a) = self.engine.take_counts(Instant::now()) {
                        self.apply(vec![a]);
                    }
                    let (actions, new) = self.engine.sps_tick(unix_ms() as i64);
                    if new || !actions.is_empty() {
                        self.apply(actions);
                    } else if self.unpublished {
                        self.publish();
                    }
                }
                _ = probe.tick() => {
                    let actions = self.engine.on_clock((unix_ms() / 1000) as i64);
                    self.look_at_copy();
                    self.apply(actions);
                    if self.engine.rehearse_forgotten() {
                        let actions = self.engine.rehearse_end();
                        self.apply(actions);
                    }
                    if *self.engine.vrchat() == Vrc::NotFound && self.query.is_some() && !self.fetching {
                        self.start_fetch(None);
                    }
                }
            }
        }
        self.shutdown().await;
    }

    fn publish(&mut self) {
        self.unpublished = false;
        let mut status = self.engine.status();
        status.sync = self.sync.view.clone();
        status.wrist = self.wrist.as_ref().map(|(_, page)| page.is_some());
        let ([twitch, joystick], book) = (self.streams.offered(), self.streams.accounts.get());
        status.stream = StreamSide {
            widgets: self.overlay.as_ref().map(|(_, page)| page.is_some()),
            twitch,
            joystick,
            signed_in: [("twitch", book.twitch.is_some()), ("joystick", book.joystick.is_some())].into_iter().filter(|s| s.1).map(|s| s.0).collect(),
            password: book.bot_password.is_some(),
        };
        self.status_tx.send_if_modified(|s| {
            if *s == status {
                false
            } else {
                *s = status;
                true
            }
        });
    }

    fn apply(&mut self, actions: Vec<Action>) {
        self.perform(actions);
        self.publish();
    }

    /// The copy on the website: look whether it is time.
    fn look_at_copy(&mut self) {
        // The stats of a rehearsal are none.
        if self.engine.rehearsing() {
            return;
        }
        let Some((server, token)) = self.account.clone().filter(|_| self.engine.link() == Link::Connected) else { return };
        let now = unix_ms() as i64;
        let Some(pick) = self.sync.begin(now) else { return };
        let (paths, state, turn, tx) = (self.sync.paths.clone(), self.sync.state.clone(), self.sync.turn, self.internal_tx.clone());
        tokio::spawn(async move {
            let outcome = copy_once(&server, &token, paths, state, pick, now, Duration::from_secs(60)).await;
            let _ = tx.send(Internal::Synced { turn, outcome });
        });
    }

    fn synced(&mut self, outcome: sync::Outcome) {
        use sync::Outcome::*;
        let now = unix_ms() as i64;
        match outcome {
            Same { account, rev, hash } => self.sync.same(account, rev, hash, now),
            Empty => self.sync.nothing_yet(),
            Ask(copy) => self.sync.ask(copy),
            Gone => self.sync.gone(),
            TooNew => self.sync.failed("Update Nyamote on this PC to sync.".into()),
            Failed(e) => self.sync.failed(e),
            Fetched { account, rev, files } => {
                if let Err(e) = sync::replace(&self.sync.paths, &files) {
                    tracing::warn!("taking over the stats from the website: {e:#}");
                    return self.sync.failed("Couldn't save the stats from the website.".into());
                }
                let actions = self.engine.rehearse_end();
                self.perform(actions);
                // Read again as at a start, so everything is checked the same way.
                let of = |key: &str| self.sync.paths.iter().find(|(k, _)| *k == key).map(|(_, p)| p.clone()).unwrap_or_default();
                self.engine.take_books(crate::engine::Books {
                    sps: crate::spstats::Book::load(&of("sps")),
                    vore: crate::vore::Book::load(&of("vore")),
                    pregnancy: crate::pregnancy::Book::load(&of("pregnancy")),
                    kinks: crate::kink::Book::load(&of("kinks")),
                    close: crate::close::Book::load(&of("close")),
                    bodies: crate::seen::Book::load(&of("bodies")),
                });
                let hash = sync::read(&self.sync.paths).hash;
                self.sync.same(account, rev, hash, now);
            }
        }
    }

    fn perform(&mut self, actions: Vec<Action>) {
        for a in actions {
            if !self.engine.rehearse_lets(&a) {
                continue;
            }
            if matches!(a, Action::SaveSps(_) | Action::SaveVore(_) | Action::SaveKink(_) | Action::SaveClose(_) | Action::SaveBodies(_) | Action::SavePregnancy(_)) {
                self.sync.saved(unix_ms() as i64, *self.engine.vrchat() != Vrc::NotFound, false);
            }
            match a {
                Action::Server(msg) => {
                    if let Some(tx) = &self.link_tx {
                        self.console.sent(&msg);
                        let _ = tx.send(msg);
                    }
                }
                Action::Osc(out) => {
                    let buf = vrchat::encode(&out);
                    if let Err(e) = self.sock.try_send_to(&buf, self.vrchat_osc) {
                        tracing::debug!("OSC send: {e}");
                    }
                }
                Action::FetchAvatar { id } => self.start_fetch(id),
                Action::Ui(ev) => {
                    self.running.ui(&ev, self.engine.streaming());
                    let _ = self.events_tx.send(ev);
                }
                Action::Shock { shocker, action, intensity, duration_ms } => {
                    self.running.shock(ShockCmd { shocker, action, intensity, duration_ms });
                }
                Action::Toy { toy, function, level } => self.running.toy(&toy, function, self.engine.toy_out(level)),
                Action::Haptic(level) => self.haptics.level(level),
                Action::Ogb(level) => {
                    if let Some(port) = self.ogb_port {
                        let buf = vrchat::encode(&OscOut::Param { name: OGB_PARAM.into(), value: Value::Float(level) });
                        let _ = self.sock.try_send_to(&buf, SocketAddr::from(([127, 0, 0, 1], port)));
                    }
                }
                Action::PressShockButton => self.press_shock_button(),
                Action::Estim(cmd) => self.running.estim(cmd),
                Action::Vest(cmd) => self.running.vest(cmd),
                Action::Lock(cmd) => self.running.lock(cmd),
                Action::Speech { settings, near } => self.running.speech(settings, near),
                Action::SizeVoice(want) => self.running.size(want),
                Action::Caption(want) => self.running.caption(want),
                Action::Teach(want) => self.running.teach(want),
                Action::SaveStreams(book) => {
                    if let Some(f) = &self.streams_file {
                        if let Err(e) = book.save(f) {
                            tracing::warn!("saving the past streams: {e:#}");
                        }
                    }
                }
                Action::SaveVoice(book) => {
                    if let Some(f) = &self.voice_file {
                        if let Err(e) = book.save(f) {
                            tracing::warn!("saving the voice file: {e:#}");
                        }
                    }
                }
                Action::SaveLocks(list) => {
                    if let Some(f) = &self.locks_file {
                        if let Err(e) = crate::integrations::locks::save_added(f, &list) {
                            tracing::warn!("saving the lock times: {e:#}");
                        }
                    }
                }
                Action::SaveSps(book) => {
                    if let Some(f) = &self.sps_file {
                        if let Err(e) = book.save(f) {
                            tracing::warn!("saving the SPS stats: {e:#}");
                        }
                    }
                }
                Action::SaveVore(book) => {
                    if let Some(f) = &self.vore_file {
                        if let Err(e) = book.save(f) {
                            tracing::warn!("saving the vore file: {e:#}");
                        }
                    }
                }
                Action::SaveKink(book) => {
                    if let Some(f) = &self.kink_file {
                        if let Err(e) = book.save(f) {
                            tracing::warn!("saving the kinks file: {e:#}");
                        }
                    }
                }
                Action::SaveClose(book) => {
                    if let Some(f) = &self.close_file {
                        if let Err(e) = book.save(f) {
                            tracing::warn!("saving the file about linked partners: {e:#}");
                        }
                    }
                }
                Action::SaveBodies(book) => {
                    if let Some(f) = &self.bodies_file {
                        if let Err(e) = book.save(f) {
                            tracing::warn!("saving the bodies file: {e:#}");
                        }
                    }
                }
                Action::SaveLast(last) => {
                    if let Some(f) = &self.last_file {
                        if let Err(e) = last.save(f) {
                            tracing::warn!("saving the last avatar: {e:#}");
                        }
                    }
                }
                Action::SavePregnancy(book) => {
                    if let Some(f) = &self.pregnancy_file {
                        if let Err(e) = book.save(f) {
                            tracing::warn!("saving the pregnancy: {e:#}");
                        }
                    }
                }
            }
        }
    }

    fn command(&mut self, cmd: Command) {
        let meant = matches!(cmd, Command::ForgetBody(_) | Command::ResetSps | Command::Vore(_) | Command::Kink(_) | Command::Pregnancy(_)) && !self.engine.rehearsing();
        let actions = match cmd {
            Command::SetSharing(on) => self.engine.set_sharing(on, StopReason::Wearer),
            Command::SetSafeMode(on) => self.engine.set_safe_mode(on),
            Command::SetSafety { n, on } => self.engine.set_safety(n, on),
            Command::AnswerAsk { viewer, admit, always } => self.engine.answer_ask(viewer, admit, always),
            Command::Kick { viewer, block, minutes } => self.engine.kick(viewer, block, minutes),
            Command::UseLook(look) => self.engine.use_look(look),
            Command::Connect { server_url, token } => {
                self.connect(server_url, token);
                Vec::new()
            }
            Command::Refetch => {
                let id = self.engine.status().avatar_id;
                self.start_fetch(id);
                Vec::new()
            }
            Command::TryTuning(t) => {
                self.engine.try_tuning(t.map(|t| *t));
                Vec::new()
            }
            Command::DismissNotices => {
                self.engine.dismiss_notices();
                Vec::new()
            }
            Command::AccountBlocked(names) => {
                self.engine.set_account_blocked(names);
                Vec::new()
            }
            Command::PickParams(tx) => {
                let _ = tx.send(self.engine.pick_params());
                Vec::new()
            }
            Command::RecordStart => self.engine.start_recording(unix_ms()),
            Command::RecordStop => self.engine.stop_recording(unix_ms()),
            Command::RecordDiscard => self.engine.discard_recording(),
            Command::ResetCounter(kind) => self.engine.reset_counter(kind),
            Command::VestTest => self.engine.vest_test(),
            Command::SpsView(tx) => {
                let _ = tx.send(self.engine.sps_view(unix_ms() as i64));
                Vec::new()
            }
            Command::Bodies(tx) => {
                let _ = tx.send(self.engine.bodies(unix_ms() as i64));
                Vec::new()
            }
            Command::ForgetBody(id) => self.engine.forget_body(&id),
            Command::PregCheck(tx) => {
                let _ = tx.send(self.engine.preg_check());
                Vec::new()
            }
            Command::PregBook(tx) => {
                let _ = tx.send(self.engine.preg_book());
                Vec::new()
            }
            Command::ResetSps => self.engine.sps_reset(),
            Command::Vore(cmd) => self.engine.vore_command(cmd),
            Command::Kink(cmd) => self.engine.kink_command(cmd),
            Command::Meet(cmd) => self.engine.meet_command(cmd),
            Command::VoreBook(tx) => {
                let _ = tx.send(self.engine.vore_book());
                Vec::new()
            }
            Command::Pregnancy(cmd) => self.engine.preg_command(cmd),
            Command::Sync(cmd) => {
                match cmd {
                    SyncCmd::Set(on) => self.sync.set(on),
                    SyncCmd::Pick(p) => self.sync.pick(p),
                    SyncCmd::Now => self.sync.look(),
                }
                self.look_at_copy();
                Vec::new()
            }
            Command::TestOverlay => {
                self.running.ui(&UiEvent::Vr { quiet: false, title: "Nyamote".into(), body: "Notifications work.".into() }, false);
                Vec::new()
            }
            Command::DownloadSpeech(lang) => {
                self.running.speech_download(lang);
                Vec::new()
            }
            Command::DownloadBetter => {
                self.running.better_download();
                Vec::new()
            }
            Command::Teach(cmd) => self.engine.teach_command(cmd),
            Command::Size(way) => self.engine.size_pressed(way),
            Command::Stream(cmd) => self.engine.stream_command(cmd),
            Command::StreamConnect(service) => {
                if self.engine.stream_settings().enabled {
                    self.streams.connect(&service);
                }
                Vec::new()
            }
            Command::StreamDisconnect(service) => {
                self.streams.disconnect(&service);
                Vec::new()
            }
            Command::BotPassword(pw) => {
                self.streams.accounts.change(|b| b.bot_password = pw.filter(|p| !p.is_empty()));
                self.streams.update(&self.engine.stream_settings());
                Vec::new()
            }
            Command::StreamAddresses(fresh, tx) => {
                if fresh {
                    self.streams.accounts.change(|b| (b.widgets, b.inbox) = (None, None));
                }
                let (widgets, inbox) = self.stream_keys();
                self.set_overlay(&self.engine.stream_settings());
                let _ = tx.send(StreamAddresses { widgets: crate::overlay::widgets_address(&widgets), inbox: crate::overlay::inbox_address(&inbox) });
                Vec::new()
            }
            Command::ReadLocks(service) => {
                self.running.lock(crate::integrations::locks::LockCmd { service, id: String::new(), seconds: 0 });
                Vec::new()
            }
            Command::Rehearse(cmd, tx) => {
                let (actions, went) = self.engine.rehearse_command(cmd);
                let _ = tx.send(went);
                actions
            }
            Command::SetIntegrations(s) => {
                self.set_integrations(*s);
                Vec::new()
            }
            Command::Shutdown(_) => unreachable!("handled in run"),
        };
        self.apply(actions);
        if meant {
            self.sync.saved(unix_ms() as i64, false, true);
        }
    }

    /// The engine first (it zeroes toys of sources going away), then the tasks.
    fn set_wrist(&mut self, key: Option<String>) {
        if let (Some((now, _)), Some(key)) = (&self.wrist, &key) {
            now.lock().unwrap().clone_from(key);
            return;
        }
        if let Some((_, Some(page))) = self.wrist.take() {
            page.abort();
        }
        self.wrist = key.map(|key| {
            let key = Arc::new(std::sync::Mutex::new(key));
            let page = crate::wrist::serve(crate::wrist::PORT, key.clone(), self.cmd.clone(), self.status_tx.subscribe());
            (key, page.map_err(|e| tracing::warn!("wrist page: {e}")).ok().map(|(_, task)| task))
        });
    }

    /// The two secrets, made when there are none.
    fn stream_keys(&self) -> (String, String) {
        let b = self.streams.accounts.get();
        if let (Some(w), Some(i)) = (b.widgets, b.inbox) {
            return (w, i);
        }
        let (w, i) = (crate::wrist::new_key(), crate::wrist::new_key());
        self.streams.accounts.change(|b| (b.widgets, b.inbox) = (Some(w.clone()), Some(i.clone())));
        (w, i)
    }

    fn set_overlay(&mut self, s: &StreamSettings) {
        if !s.enabled {
            if let Some((_, Some(page))) = self.overlay.take() {
                page.abort();
            }
            return;
        }
        let (widgets, inbox) = self.stream_keys();
        let keys = Keys { widgets, inbox: if s.address { inbox } else { String::new() } };
        if let Some((now, Some(_))) = &self.overlay {
            *now.lock().unwrap() = keys;
            return;
        }
        let keys = Arc::new(std::sync::Mutex::new(keys));
        let page = crate::overlay::serve(crate::overlay::PORT, keys.clone(), self.stream_events.clone(), self.status_tx.subscribe(), self.sounds_dir.clone());
        self.overlay = Some((keys, page.map_err(|e| tracing::warn!("widgets: {e}")).ok().map(|(_, task)| task)));
    }

    fn set_integrations(&mut self, s: IntegrationSettings) {
        let wanted = self.engine.wants_people();
        self.set_wrist(s.xsoverlay.wrist_key.clone().filter(|_| s.xsoverlay.wrist));
        let actions = self.engine.set_integrations(s.clone());
        self.set_overlay(&s.streaming);
        self.streams.update(&s.streaming);
        self.apply(actions);
        self.engine.forget_company();
        // Names were not kept until now, so look who is there already.
        if let Some((dir, tx)) = self.vrc_log.clone().filter(|_| !wanted && self.engine.wants_people()) {
            tokio::task::spawn_blocking(move || {
                for ev in vrclog::catch_up(&dir).into_iter().filter(|e| matches!(e, vrclog::LogEvent::Me(_) | vrclog::LogEvent::Player { .. })) {
                    let _ = tx.send(ev);
                }
            });
        }
        self.running.update(&s);
    }

    fn connect(&mut self, server_url: Option<String>, token: Option<String>) {
        if let Some(old) = self.link.take() {
            old.task.abort();
        }
        self.link_tx = None;
        self.sync.stop();
        self.account = server_url.clone().zip(token.clone());
        let (link, actions) = match (server_url.clone(), token) {
            (Some(url), Some(token)) => {
                let (tx, rx) = mpsc::unbounded_channel();
                let task = tokio::spawn(link::run(url, token, tx));
                self.link = Some(LinkTask { task, events: rx });
                (Link::Connecting, self.engine.on_disconnected(Link::Connecting))
            }
            _ => (Link::Unpaired, self.engine.on_disconnected(Link::Unpaired)),
        };
        self.engine.set_link(link, server_url);
        self.apply(actions);
    }

    fn link_event(&mut self, ev: LinkEvent) {
        let actions = match ev {
            LinkEvent::Connecting => {
                // Under maintenance or suspended, keep saying so while it checks again.
                if !matches!(self.engine.link(), Link::Maintenance | Link::Suspended) {
                    let url = self.engine.status().server_url;
                    self.engine.set_link(Link::Connecting, url);
                }
                Vec::new()
            }
            LinkEvent::Maintenance(note) => {
                self.link_tx = None;
                self.console.note("Server under maintenance", note.message.as_deref().unwrap_or("it checks again by itself"));
                self.engine.on_maintenance(note)
            }
            LinkEvent::Suspended(note) => {
                self.link_tx = None;
                if self.engine.link() != Link::Suspended {
                    self.console.note("Account suspended", "it checks again by itself");
                }
                self.engine.on_suspended(note)
            }
            LinkEvent::Connected(tx) => {
                self.link_tx = Some(tx);
                self.console.note("Connected", self.engine.status().server_url.as_deref().unwrap_or_default());
                self.sync.look();
                self.engine.on_connected()
            }
            LinkEvent::Msg(msg) => {
                self.console.received(&msg);
                if matches!(msg, nyamote_protocol::bridge::ServerMsg::Welcome { .. }) {
                    self.look_at_copy();
                }
                self.engine.on_server(msg, Instant::now())
            }
            LinkEvent::Disconnected { error } => {
                self.link_tx = None;
                self.console.note("Not connected, trying again", &error);
                // Losing the connection doesn't lift a suspension.
                let link = if self.engine.link() == Link::Suspended { Link::Suspended } else { Link::Connecting };
                self.engine.on_disconnected(link)
            }
            LinkEvent::Rejected => {
                self.link_tx = None;
                self.link = None;
                self.console.note("Server refused this PC", "pair it again");
                self.engine.on_disconnected(Link::Rejected)
            }
        };
        self.apply(actions);
    }

    /// OSC should only come from VRChat on this PC (we listen on every interface, see `oscquery_host`).
    fn from_this_pc(&mut self, ip: IpAddr) -> bool {
        if ip.is_loopback() || self.local_ips.contains(&ip) {
            return true;
        }
        // Addresses change (Wi-Fi, VPN); look again before refusing.
        self.local_ips = local_ips();
        self.local_ips.contains(&ip)
    }

    fn osc(&mut self, buf: &[u8]) {
        let msgs = vrchat::decode(buf);
        if msgs.is_empty() {
            return;
        }
        if *self.engine.vrchat() == Vrc::NotFound {
            // VRChat is talking even though its OSCQuery service was not found.
            self.engine.set_vrchat(Vrc::Files);
            if !self.engine.has_avatar() && !self.fetching {
                self.start_fetch(None);
            }
        }
        let mut actions = Vec::new();
        for m in msgs {
            match m {
                OscIn::Param { name, value } => actions.extend(self.engine.on_param(&name, value)),
                OscIn::AvatarChange(id) => actions.extend(self.engine.on_avatar_change(id)),
            }
        }
        // Hundreds of values can come in a second. What must happen happens now; the window hears of it at the next flush.
        self.perform(actions);
        self.unpublished = true;
    }

    /// `_ShockButton_Pressed` true, then false: to VRChat (the avatar's button) and, when mDNS found
    /// it, straight to the Shock Button app on this PC. The app keeps its own strength and cooldown.
    fn press_shock_button(&self) {
        let mut to = vec![self.vrchat_osc];
        if let Some(port) = self.shock_button_port {
            to.push(SocketAddr::from(([127, 0, 0, 1], port)));
        }
        let press = |on| {
            vrchat::encode(&OscOut::Param { name: nyamote_protocol::rules::SHOCK_BUTTON_PRESS.into(), value: Value::Bool(on) })
        };
        for addr in &to {
            let _ = self.sock.try_send_to(&press(true), *addr);
        }
        let sock = self.sock.clone();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(500)).await;
            for addr in &to {
                let _ = sock.try_send_to(&press(false), *addr);
            }
        });
    }

    fn found(&mut self, f: Found) {
        match f {
            Found::ShockButton(port) => {
                tracing::info!("Shock Button app: {port:?}");
                self.shock_button_port = port;
            }
            Found::Ogb(None) => {
                let _ = self.internal_tx.send(Internal::Ogb(None));
            }
            Found::Ogb(Some(query)) => {
                let tx = self.internal_tx.clone();
                tokio::spawn(async move {
                    let _ = tx.send(Internal::Ogb(vrchat::osc_port(query).await));
                });
            }
            Found::Up { name, addr } => {
                tracing::info!("found {name} at {addr}");
                if self.fixed_query.is_none() && self.query != Some(addr) {
                    self.query = Some(addr);
                    self.start_fetch(None);
                }
            }
            Found::Gone { name } => {
                tracing::info!("{name} went away");
                if self.fixed_query.is_none() {
                    self.query = None;
                    self.engine.set_vrchat(Vrc::NotFound);
                    let actions = self.engine.on_avatar_unloaded();
                    self.apply(actions);
                }
            }
        }
    }

    fn start_fetch(&mut self, id: Option<String>) {
        self.fetch_gen += 1;
        self.fetching = true;
        let gen = self.fetch_gen;
        let (query, dir, tx) = (self.query, self.osc_dir.clone(), self.internal_tx.clone());
        tokio::spawn(async move {
            let fetched = fetch(query, id, dir).await;
            let _ = tx.send(Internal::Fetched { gen, fetched });
        });
    }

    fn fetched(&mut self, f: Fetched) {
        if f.query_ok {
            if let Some(q) = self.query {
                self.engine.set_vrchat(Vrc::OscQuery { addr: q.to_string() });
            }
        } else if matches!(self.engine.vrchat(), Vrc::OscQuery { .. }) {
            self.engine.set_vrchat(Vrc::NotFound);
        }
        let mut actions = self.engine.set_vrc_user(f.vrc_user);
        match (f.desc, f.requested) {
            (Some(desc), _) if desc.id.is_some() => actions.extend(self.engine.on_avatar(desc)),
            // We know the id from `/avatar/change` but nothing describes it: share it with no
            // parameter list, so the server still knows which avatar is on.
            (_, Some(id)) => actions.extend(self.engine.on_avatar(AvatarDesc { id: Some(id), ..AvatarDesc::default() })),
            (Some(_), None) if f.query_ok => actions.extend(self.engine.on_avatar_unloaded()),
            _ => {}
        }
        self.apply(actions);
    }

    async fn shutdown(&mut self) {
        let mut actions = self.engine.rehearse_end();
        actions.extend(self.engine.set_sharing(false, StopReason::AppClosing));
        actions.extend(self.engine.stop_toys());
        // Before everything on the avatar goes back.
        actions.extend(self.engine.bodies_end(unix_ms() as i64));
        actions.extend(self.engine.preg_close());
        actions.extend(self.engine.sps_end());
        actions.extend(self.engine.kink_end());
        actions.extend(self.engine.vore_end());
        self.engine.cum_end(&mut actions);
        self.engine.react_end(&mut actions);
        self.engine.arousal_end(&mut actions);
        self.engine.robot_end(&mut actions);
        self.engine.sweat_end(&mut actions);
        self.engine.musk_end(&mut actions);
        self.engine.together_end(&mut actions);
        self.engine.size_end(&mut actions);
        self.apply(actions);
        // Dropping the device feeds lets them stop every toy before the process ends.
        self.running.update(&IntegrationSettings::default());
        self.sync.save();
        let last = self.sync.unsent();
        if self.link_tx.take().is_some() {
            // Give the link a moment to write the last message.
            let link = tokio::time::sleep(Duration::from_millis(300));
            let copy = async {
                let (server, token) = self.account.clone().filter(|_| last)?;
                let now = unix_ms() as i64;
                Some(copy_once(&server, &token, self.sync.paths.clone(), self.sync.state.clone(), None, now, Duration::from_millis(2500)).await)
            };
            // Anything but a copy that got there waits for the next start.
            if let (_, Some(sync::Outcome::Same { account, rev, hash })) = tokio::join!(link, copy) {
                self.sync.same(account, rev, hash, unix_ms() as i64);
            }
        }
        if let Some(l) = self.link.take() {
            l.task.abort();
        }
        if let Some(d) = self.mdns.take() {
            let _ = d.shutdown();
        }
    }
}

/// Look at both sides once.
async fn copy_once(server: &str, token: &str, paths: Vec<(&'static str, PathBuf)>, state: sync::State, pick: Option<sync::Pick>, now: i64, most: Duration) -> sync::Outcome {
    let client = match sync::Client::new(server, token, most) {
        Ok(c) => c,
        Err(e) => return sync::Outcome::Failed(e.to_string()),
    };
    match tokio::task::spawn_blocking(move || sync::read(&paths)).await {
        Ok(pc) => client.run(&state, pc, pick, now).await,
        Err(_) => sync::Outcome::Failed("Couldn't read the stats here.".into()),
    }
}

fn local_ips() -> Vec<IpAddr> {
    if_addrs::get_if_addrs().map(|v| v.into_iter().map(|i| i.ip()).collect()).unwrap_or_default()
}

/// Read the avatar: OSCQuery first (retrying briefly, since VRChat updates it a moment after
/// `/avatar/change`), then the config file, which also tells us the VRChat user id.
async fn fetch(query: Option<SocketAddr>, requested: Option<String>, osc_dir: Option<PathBuf>) -> Fetched {
    let mut query_ok = false;
    let mut desc = None;
    if let Some(q) = query {
        for attempt in 0..4 {
            if attempt > 0 {
                tokio::time::sleep(Duration::from_millis(400)).await;
            }
            match vrchat::fetch_avatar(q).await {
                Ok(d) => {
                    query_ok = true;
                    let matches = requested.is_none() || d.id == requested;
                    if matches {
                        desc = Some(d);
                        break;
                    }
                }
                Err(e) => {
                    tracing::debug!("OSCQuery {q}: {e}");
                    break;
                }
            }
        }
    }
    let id = desc.as_ref().and_then(|d: &AvatarDesc| d.id.clone()).or_else(|| requested.clone());
    let mut vrc_user = None;
    if let (Some(dir), Some(id)) = (osc_dir, id) {
        let file = tokio::task::spawn_blocking(move || vrchat::read_avatar_file(&dir, &id)).await.ok().flatten();
        if let Some((user, file_desc)) = file {
            vrc_user = Some(user);
            match desc.as_mut() {
                None => desc = Some(file_desc),
                // OSCQuery has no avatar name; the config file does.
                Some(d) if d.name.as_deref().map_or(true, |n| n.trim().is_empty()) => d.name = file_desc.name,
                Some(_) => {}
            }
        }
    }
    Fetched { query_ok, requested, desc, vrc_user }
}
