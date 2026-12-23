//! Other OSC apps Nyamote works with when they run: the VRC Shock Button (viewers may press it),
//! Pregnancy-OSC (its status shows on the panel) and OSCLeash (Nyamote's leash gives way to it). All are
//! found by their process names; Nyamote never changes their settings.

use std::time::Duration;

use tokio::sync::mpsc;

use super::procs::Processes;
use super::Event;

const CHECK_EVERY: Duration = Duration::from_secs(10);

/// Which of the apps run now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize)]
pub struct OtherApps {
    pub shock_button: bool,
    pub pregnancy: bool,
    pub oscleash: bool,
    /// OBS or another program for streaming.
    pub streaming: bool,
}

/// Lower case, without spaces, dashes or underscores, so "VRC Shock Button.exe" and
/// "Pregnancy-OSC-0.3.0-windows.exe" match whatever their version or spelling.
fn squash(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, ' ' | '-' | '_')).flat_map(char::to_lowercase).collect()
}

pub fn running(names: &[String]) -> OtherApps {
    let names: Vec<String> = names.iter().map(|n| squash(n)).collect();
    OtherApps {
        shock_button: names.iter().any(|n| n.contains("shockbutton")),
        pregnancy: names.iter().any(|n| n.contains("pregnancyosc") || n.contains("pregsyscompanion")),
        // OSCLeash.exe, OSCLeash-pyinstaller.exe or OSCLeash-Nuitka.exe.
        oscleash: names.iter().any(|n| n.starts_with("oscleash")),
        streaming: names.iter().any(|n| {
            let n = n.trim_end_matches(".exe");
            ["obs", "obs64", "obs32", "obsstudio"].contains(&n) || ["streamlabs", "twitchstudio", "xsplit", "tiktoklivestudio"].iter().any(|s| n.starts_with(s))
        }),
    }
}

/// The Shock Button app's OSC service, as it names itself over mDNS.
pub fn is_shock_button_service(instance: &str) -> bool {
    squash(instance).contains("shockbutton")
}

/// Sends [`Event::Apps`] whenever one of the apps starts or stops.
pub async fn watch(mut procs: impl Processes, tx: mpsc::UnboundedSender<Event>) {
    let mut last = None;
    let mut tick = tokio::time::interval(CHECK_EVERY);
    loop {
        tick.tick().await;
        let names = match tokio::task::spawn_blocking(move || {
            let n = procs.names();
            (procs, n)
        })
        .await
        {
            Ok((p, n)) => {
                procs = p;
                n
            }
            Err(_) => return,
        };
        let now = running(&names);
        if last != Some(now) {
            last = Some(now);
            if tx.send(Event::Apps(now)).is_err() {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fake(Vec<Vec<String>>);
    impl Processes for Fake {
        fn names(&mut self) -> Vec<String> {
            if self.0.len() > 1 {
                self.0.remove(0)
            } else {
                self.0[0].clone()
            }
        }
    }

    #[test]
    fn finds_the_apps() {
        let r = running(&["vrc shock button.exe".into(), "pregnancy-osc-0.3.0-windows.exe".into()]);
        assert_eq!(r, OtherApps { shock_button: true, pregnancy: true, ..Default::default() });
        for exe in ["OSCLeash.exe", "OSCLeash-pyinstaller.exe", "oscleash-nuitka.exe"] {
            assert!(running(&[exe.into()]).oscleash, "{exe}");
        }
        assert!(!running(&["notoscleash.exe".into()]).oscleash);
        assert!(["obs64.exe", "Streamlabs OBS.exe", "obs"].iter().all(|n| running(&[(*n).into()]).streaming));
        assert!(!running(&["obsidian.exe".into(), "jobs.exe".into()]).streaming);
        assert_eq!(running(&["vrchat.exe".into(), "shockosc.exe".into()]), OtherApps::default());
        assert!(is_shock_button_service("Shock Button") && is_shock_button_service("VRC-Shock-Button-1234"));
        assert!(!is_shock_button_service("VRChat-Client-ABC") && !is_shock_button_service("Nyamote-1"));
    }

    #[tokio::test(start_paused = true)]
    async fn reports_changes_only() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        let fake = Fake(vec![vec![], vec![], vec!["VRC Shock Button.exe".into()]]);
        tokio::spawn(watch(fake, tx));
        assert_eq!(rx.recv().await, Some(Event::Apps(OtherApps::default())));
        assert_eq!(rx.recv().await, Some(Event::Apps(OtherApps { shock_button: true, ..Default::default() })));
    }
}
