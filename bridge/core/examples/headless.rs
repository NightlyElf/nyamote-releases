//! The bridge without a window, for testing and for servers with no desktop.
//!
//! ```text
//! cargo run -p nyamote-bridge-core --example headless -- pair http://127.0.0.1:2391 ABC234
//! cargo run -p nyamote-bridge-core --example headless -- run [--vrchat-osc 127.0.0.1:9000]
//!     [--vrchat-query 127.0.0.1:9010] [--osc-in 9001] [--query-port 0] [--no-mdns] [--no-files]
//! ```
//!
//! Both take `--data <dir>` (default `./nyamote-bridge-data`). While running, type `stop`, `start`,
//! `safe on`, `safe off`, `refetch`, `status` or `quit`.

use std::net::SocketAddr;
use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use nyamote_bridge::{pair, start, Command, Options, Settings};
use tokio::io::{AsyncBufReadExt, BufReader};

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()))
        .init();
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let data = take_value(&mut args, "--data")?.map(PathBuf::from).unwrap_or_else(|| "nyamote-bridge-data".into());
    match args.first().map(String::as_str) {
        Some("pair") => {
            let [_, server, code] = &args[..] else { bail!("usage: pair <server> <code>") };
            let server = pair::normalize_url(server)?;
            let paired = pair::pair(&server, code, &pair::device_name()).await?;
            let mut s = Settings::load(&data);
            s.server_url = Some(server);
            s.token = Some(paired.token);
            s.user = Some(paired.user.clone());
            s.save(&data)?;
            println!("paired with {}'s account; settings in {}", paired.user, data.display());
            Ok(())
        }
        Some("run") => run(&data, args.split_off(1)).await,
        _ => bail!("usage: headless [--data <dir>] pair <server> <code> | run [options]"),
    }
}

fn take_value(args: &mut Vec<String>, flag: &str) -> Result<Option<String>> {
    let Some(i) = args.iter().position(|a| a == flag) else { return Ok(None) };
    if i + 1 >= args.len() {
        bail!("{flag} needs a value");
    }
    let v = args.remove(i + 1);
    args.remove(i);
    Ok(Some(v))
}

fn take_flag(args: &mut Vec<String>, flag: &str) -> bool {
    let found = args.iter().position(|a| a == flag);
    if let Some(i) = found {
        args.remove(i);
    }
    found.is_some()
}

async fn run(data: &std::path::Path, mut args: Vec<String>) -> Result<()> {
    let settings = Settings::load(data);
    let mut opts =
        Options { server_url: settings.server_url.clone(), token: settings.token.clone(), safe_mode: settings.safe_mode, ..Options::default() };
    if let Some(v) = take_value(&mut args, "--vrchat-osc")? {
        opts.vrchat_osc = v.parse::<SocketAddr>().context("--vrchat-osc")?;
    }
    if let Some(v) = take_value(&mut args, "--vrchat-query")? {
        opts.vrchat_query = Some(v.parse().context("--vrchat-query")?);
    }
    if let Some(v) = take_value(&mut args, "--osc-in")? {
        opts.osc_in_port = v.parse().context("--osc-in")?;
    }
    if let Some(v) = take_value(&mut args, "--query-port")? {
        opts.oscquery_port = v.parse().context("--query-port")?;
    }
    if take_flag(&mut args, "--no-mdns") {
        opts.advertise = false;
        opts.discover = false;
    }
    if take_flag(&mut args, "--no-files") {
        opts.osc_dir = None;
        opts.vrchat_log_dir = None;
    }
    if !args.is_empty() {
        bail!("unknown arguments: {args:?}");
    }
    if !settings.paired() {
        println!("not paired yet: run `pair <server> <code>` first (continuing without a server)");
    }

    let handle = start(opts).await?;
    println!("OSC in on port {}, OSCQuery on port {} ({})", handle.ports.osc_in, handle.ports.oscquery, handle.ports.service);

    let mut status = handle.watch_status();
    tokio::spawn(async move {
        while status.changed().await.is_ok() {
            let s = status.borrow_and_update().clone();
            println!(
                "status: link={:?} vrchat={:?} avatar={} ({} params) sharing={} safe={} viewers={}",
                s.link,
                s.vrchat,
                s.avatar_name.as_deref().or(s.avatar_id.as_deref()).unwrap_or("-"),
                s.param_count,
                s.sharing,
                s.safe_mode,
                s.viewers.len()
            );
        }
    });
    let mut events = handle.events();
    tokio::spawn(async move {
        while let Ok(ev) = events.recv().await {
            println!("event: {}", serde_json::to_string(&ev).unwrap_or_default());
        }
    });

    let mut lines = BufReader::new(tokio::io::stdin()).lines();
    loop {
        let line = tokio::select! {
            l = lines.next_line() => l?,
            _ = tokio::signal::ctrl_c() => None,
        };
        let Some(line) = line else { break };
        match line.trim() {
            "stop" => handle.send(Command::SetSharing(false)),
            "start" => handle.send(Command::SetSharing(true)),
            "safe on" => handle.send(Command::SetSafeMode(true)),
            "safe off" => handle.send(Command::SetSafeMode(false)),
            "refetch" => handle.send(Command::Refetch),
            "status" => println!("{}", serde_json::to_string_pretty(&handle.status())?),
            "quit" => break,
            "" => {}
            other => println!("unknown command {other:?}"),
        }
    }
    handle.shutdown().await;
    Ok(())
}
