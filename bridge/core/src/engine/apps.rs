//! The VRC Shock Button, Pregnancy-OSC and the VPS pregnancy system: when they show on the panel, when
//! a viewer's press may reach the button, and the VPS fertile switch the wearer's cycle drives. What the
//! bridge writes when it runs a pregnancy itself is in `preg.rs`.

use std::time::{Duration, Instant};

use nyamote_protocol::bridge::{BridgeMsg, Pregnancy};
use nyamote_protocol::rules::{PREGNANCY_PARAMS, PREG_HIDE, SHOCK_BUTTON_PRESS, VPS_FERTILE};
use nyamote_protocol::{cycle, Value};

use super::{Action, Engine, OscOut};
use crate::integrations::apps::OtherApps;
use crate::integrations::xsoverlay::Topic;
use crate::integrations::{StreamMode, MAX_BUTTON_COOLDOWN_S, MIN_BUTTON_COOLDOWN_S};

/// The avatar parameters Pregnancy-OSC writes.
pub(super) const IS_PREGNANT: &str = "IsPregnant";
pub(super) const CHILD_COUNT: &str = "ChildCount";
pub(super) const GESTATION: &str = "Gestation";

impl Engine {
    pub(super) fn avatar_has(&self, name: &str) -> bool {
        self.avatar.as_ref().is_some_and(|a| a.params.contains_key(name))
    }

    pub(super) fn avatar_value(&self, name: &str) -> Option<Value> {
        self.avatar.as_ref().and_then(|a| a.values.get(name).copied())
    }

    /// The wearer allows it, the app runs and the avatar has the button.
    pub(super) fn shock_button_ready(&self) -> bool {
        self.integ.settings.shock_button_on() && self.status.integrations.apps.shock_button && self.avatar_has(SHOCK_BUTTON_PRESS)
    }

    /// Pregnancy-OSC runs and the avatar has its parameters.
    pub(super) fn pregnancy_osc(&self) -> bool {
        self.status.integrations.apps.pregnancy && self.avatar_has(IS_PREGNANT)
    }

    /// The wearer shows it, and the avatar has Pregnancy-OSC (with the app running) or VPS.
    pub(super) fn pregnancy_ready(&self) -> bool {
        self.integ.settings.pregnancy_on() && (self.pregnancy_osc() || self.stage_param().is_some())
    }

    fn pregnancy_status(&self) -> Option<Pregnancy> {
        if !self.pregnancy_ready() {
            return None;
        }
        if !self.pregnancy_osc() {
            return self.preg_status();
        }
        let num = |n| self.avatar_value(n).map(|v| v.as_f32()).filter(|v| v.is_finite()).unwrap_or(0.0);
        Some(Pregnancy {
            pregnant: num(IS_PREGNANT) != 0.0,
            progress: (num(GESTATION).clamp(0.0, 1.0) * 100.0).round() as u8,
            children: num(CHILD_COUNT).clamp(0.0, 255.0) as u8,
            ..Pregnancy::default()
        })
    }

    /// After anything that may show, hide or change the button or the status card.
    pub(super) fn push_apps(&mut self, out: &mut Vec<Action>) {
        self.push_integrations(out);
        let now = self.pregnancy_status();
        if now != self.status.integrations.pregnancy {
            let was = std::mem::replace(&mut self.status.integrations.pregnancy, now.clone());
            if let (Some(was), Some(now)) = (&was, &now) {
                self.preg_news(out, was, now);
            }
            self.server(out, BridgeMsg::Pregnancy { status: now });
        }
    }

    pub(super) fn on_apps(&mut self, apps: OtherApps, out: &mut Vec<Action>) {
        self.status.integrations.apps = apps;
        self.set_streaming();
        self.push_apps(out);
        out.extend(self.drive_leash());
    }

    /// OscGoesBrrr runs here, or not any more.
    pub fn set_ogb(&mut self, there: bool) {
        self.status.integrations.ogb = there;
    }

    pub fn streaming(&self) -> bool {
        self.status.integrations.streaming
    }

    /// Whether the window hides names now.
    pub(super) fn set_streaming(&mut self) {
        let was = self.status.integrations.streaming;
        self.status.integrations.streaming = match self.integ.settings.stream {
            StreamMode::Off => false,
            StreamMode::Auto => self.status.integrations.apps.streaming || self.show.live.running,
            StreamMode::On => true,
        };
        if self.status.integrations.streaming && !was {
            // It may name someone from before.
            self.kink_forget_last();
        }
    }

    pub(super) fn on_app_param(&mut self, name: &str, out: &mut Vec<Action>) {
        if PREGNANCY_PARAMS.contains(&name) || name == PREG_HIDE {
            self.push_apps(out);
        }
    }

    /// The wearer's cycle from the server.
    pub(super) fn on_cycle(&mut self, start: i64, length: i64, fertile: bool) {
        self.cycle = (start, length, fertile);
        self.fertile_sent = None;
    }

    /// Every few seconds, with the wall clock: the VPS fertile switch follows the wearer's cycle. It
    /// is sent when the wanted value changes and again after an avatar (re)load, which resets it.
    pub fn on_clock(&mut self, unix: i64) -> Vec<Action> {
        let mut out = Vec::new();
        let (start, length, drive) = self.cycle;
        if !drive || length <= 0 || !self.integ.settings.pregnancy_on() {
            return out;
        }
        let Some(a) = self.avatar.as_mut() else { return out };
        let Some(p) = a.params.get(VPS_FERTILE).filter(|p| p.access.writable()) else { return out };
        let want = cycle::fertile_at(start, length, unix);
        if self.fertile_sent.as_ref().is_some_and(|(id, on)| *id == a.id && *on == want) {
            return out;
        }
        let value = Value::Bool(want).coerce(p.kind);
        // VRChat's echo is then not a change.
        a.values.insert(VPS_FERTILE.to_owned(), value);
        self.fertile_sent = Some((a.id.clone(), want));
        out.push(Action::Osc(OscOut::Param { name: VPS_FERTILE.to_owned(), value }));
        out
    }

    /// A viewer pressed the Shock Button. Every rule is checked again here, on the wearer's PC.
    pub(super) fn on_shock_button(&mut self, now: Instant) -> Vec<Action> {
        if !self.devices_allowed() || !self.shock_button_ready() {
            return Vec::new();
        }
        let secs = self.integ.settings.adult.shock_button.cooldown_s.clamp(MIN_BUTTON_COOLDOWN_S, MAX_BUTTON_COOLDOWN_S);
        let gap = Duration::from_secs(secs.into());
        if self.integ.last_button.is_some_and(|last| now.saturating_duration_since(last) < gap) {
            return Vec::new();
        }
        self.integ.last_button = Some(now);
        let mut out = vec![Action::PressShockButton];
        self.vr(&mut out, Topic::Shocks, 2, "Shock Button", "A viewer pressed it.");
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::{desc_with, ready};
    use crate::integrations::{Event, IntegrationSettings};
    use crate::engine::UiEvent;
    use nyamote_protocol::bridge::{IntegrationState, PregnancySource, ServerMsg};
    use nyamote_protocol::rules::VPS_STAGE;
    use nyamote_protocol::ParamKind;

    fn adult(button: bool, pregnancy: bool) -> IntegrationSettings {
        let mut s = IntegrationSettings::default();
        s.adult.shock_button.enabled = button;
        s.adult.pregnancy.enabled = pregnancy;
        s
    }

    fn sent_state(out: &[Action]) -> Option<IntegrationState> {
        out.iter().rev().find_map(|a| match a {
            Action::Server(BridgeMsg::Integrations(s)) => Some(s.clone()),
            _ => None,
        })
    }

    fn pregnancy(out: &[Action]) -> Option<Option<Pregnancy>> {
        out.iter().rev().find_map(|a| match a {
            Action::Server(BridgeMsg::Pregnancy { status }) => Some(status.clone()),
            _ => None,
        })
    }

    #[test]
    fn button_shows_only_when_everything_is_there() {
        let mut e = ready();
        e.set_integrations(adult(true, false));
        assert!(!e.integration_state().shock_button, "no app yet");
        let out = e.on_integration(Event::Apps(OtherApps { shock_button: true, ..Default::default() }), Instant::now());
        assert!(sent_state(&out).is_none(), "the avatar has no button");
        let out = e.on_avatar(desc_with(&[(SHOCK_BUTTON_PRESS, ParamKind::Bool)]));
        assert!(sent_state(&out).is_some_and(|s| s.shock_button));
        let out = e.set_integrations(adult(false, false));
        assert!(sent_state(&out).is_some_and(|s| !s.shock_button));
    }

    #[test]
    fn another_apps_pregnancy_tells_xsoverlay() {
        let mut e = ready();
        e.preg_tick(100_000);
        let mut s = IntegrationSettings::default();
        s.xsoverlay.enabled = true;
        e.set_integrations(s);
        let app = Pregnancy { source: PregnancySource::Companion, ..Default::default() };
        let told = |e: &mut Engine, was: &Pregnancy, now: &Pregnancy| {
            let mut out = Vec::new();
            e.preg_news(&mut out, was, now);
            out.iter().filter_map(|a| if let Action::Ui(UiEvent::Vr { title, .. }) = a { Some(title.clone()) } else { None }).collect::<Vec<_>>()
        };
        let on = Pregnancy { pregnant: true, week10: Some(1), ..app.clone() };
        assert_eq!(told(&mut e, &app, &on), ["You're pregnant"]);
        let at = |week10, labor, movement| Pregnancy { week10: Some(week10), labor, movement, ..on.clone() };
        assert_eq!(told(&mut e, &at(119, 0, 0), &at(121, 0, 0)), ["Week 12"]);
        assert!(told(&mut e, &at(121, 0, 0), &at(122, 0, 0)).is_empty());
        assert!(told(&mut e, &at(10, 0, 0), &at(300, 0, 0)).is_empty(), "a jump is not time going by");
        assert_eq!(told(&mut e, &at(390, 0, 0), &at(390, 1, 0)), ["Labor has started"]);
        assert!(told(&mut e, &at(200, 0, 0), &at(200, 0, 2)).is_empty(), "kicks start switched off");
        let own = |labor| Pregnancy { source: PregnancySource::Nyamote, ..at(390, labor, 0) };
        assert!(told(&mut e, &own(0), &own(1)).is_empty(), "Nyamote's own is told once, elsewhere");
        e.preg_leaving();
        assert!(told(&mut e, &app, &on).is_empty(), "an avatar that loads says nothing new");
    }

    #[test]
    fn presses_are_checked_and_spaced() {
        let mut e = ready();
        e.set_integrations(adult(true, false));
        e.on_integration(Event::Apps(OtherApps { shock_button: true, ..Default::default() }), Instant::now());
        e.on_avatar(desc_with(&[(SHOCK_BUTTON_PRESS, ParamKind::Bool)]));
        let t = Instant::now();
        let press = |e: &mut Engine, at| e.on_server(ServerMsg::ShockButton, at).contains(&Action::PressShockButton);
        assert!(press(&mut e, t));
        assert!(!press(&mut e, t + Duration::from_secs(5)), "within the 15 s cooldown");
        assert!(press(&mut e, t + Duration::from_secs(16)));
        e.set_safe_mode(true);
        assert!(!press(&mut e, t + Duration::from_secs(40)), "safety mode blocks it");
        e.set_safe_mode(false);
        e.on_param(nyamote_protocol::rules::PANEL_LOCK, Value::Bool(true));
        assert!(!press(&mut e, t + Duration::from_secs(60)), "panel lock blocks it");
        e.on_param(nyamote_protocol::rules::PANEL_LOCK, Value::Bool(false));
        e.on_integration(Event::Apps(OtherApps::default()), Instant::now());
        assert!(!press(&mut e, t + Duration::from_secs(80)), "the app closed");
    }

    #[test]
    fn pregnancy_status_follows_the_avatar() {
        let mut e = ready();
        e.set_integrations(adult(false, true));
        e.on_avatar(desc_with(&[(IS_PREGNANT, ParamKind::Bool), (CHILD_COUNT, ParamKind::Int), (GESTATION, ParamKind::Float)]));
        let out = e.on_integration(Event::Apps(OtherApps { pregnancy: true, ..Default::default() }), Instant::now());
        assert_eq!(pregnancy(&out), Some(Some(Pregnancy { pregnant: false, progress: 0, children: 0, ..Default::default() })));
        assert!(sent_state(&out).is_some_and(|s| s.pregnancy));
        e.on_param(IS_PREGNANT, Value::Bool(true));
        let out = e.on_param(GESTATION, Value::Float(0.426));
        assert_eq!(pregnancy(&out), Some(Some(Pregnancy { pregnant: true, progress: 43, children: 0, ..Default::default() })));
        assert!(pregnancy(&e.on_param(GESTATION, Value::Float(0.428))).is_none(), "same percent, nothing sent");
        let out = e.on_integration(Event::Apps(OtherApps::default()), Instant::now());
        assert_eq!(pregnancy(&out), Some(None));
    }

    #[test]
    fn vps_pregnancy_needs_no_app() {
        let mut e = ready();
        e.set_integrations(adult(false, true));
        let out = e.on_avatar(desc_with(&[(VPS_STAGE, ParamKind::Float), (VPS_FERTILE, ParamKind::Bool)]));
        assert_eq!(pregnancy(&out), Some(Some(Pregnancy { pregnant: false, progress: 0, children: 0, ..Default::default() })));
        let out = e.on_param(VPS_STAGE, Value::Float(0.5));
        assert_eq!(pregnancy(&out), Some(Some(Pregnancy { pregnant: true, progress: 50, children: 0, week10: Some(200), ..Default::default() })));
    }

    fn fertile_sets(out: &[Action]) -> Vec<Value> {
        out.iter()
            .filter_map(|a| match a {
                Action::Osc(OscOut::Param { name, value }) if name == VPS_FERTILE => Some(*value),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_cycle_drives_the_vps_fertile_switch() {
        let day = 86_400;
        let mut e = ready();
        e.on_avatar(desc_with(&[(VPS_STAGE, ParamKind::Float), (VPS_FERTILE, ParamKind::Bool)]));
        e.on_server(ServerMsg::Cycle { start: 0, length: 28 * day, fertile: true }, Instant::now());
        assert!(fertile_sets(&e.on_clock(12 * day)).is_empty(), "18+ pregnancy is off");
        e.set_integrations(adult(false, true));
        assert_eq!(fertile_sets(&e.on_clock(12 * day)), vec![Value::Bool(true)]);
        assert!(fertile_sets(&e.on_clock(12 * day + 5)).is_empty(), "sent once");
        assert_eq!(fertile_sets(&e.on_clock(17 * day)), vec![Value::Bool(false)], "the window closed");
        e.on_avatar(desc_with(&[(VPS_STAGE, ParamKind::Float), (VPS_FERTILE, ParamKind::Bool)]));
        assert_eq!(fertile_sets(&e.on_clock(17 * day)), vec![Value::Bool(false)], "again after a reload");
        e.on_server(ServerMsg::Cycle { start: 0, length: 28 * day, fertile: false }, Instant::now());
        assert!(fertile_sets(&e.on_clock(12 * day)).is_empty(), "the wearer turned it off");
        e.on_avatar(desc_with(&[(IS_PREGNANT, ParamKind::Bool)]));
        e.on_server(ServerMsg::Cycle { start: 0, length: 28 * day, fertile: true }, Instant::now());
        assert!(fertile_sets(&e.on_clock(12 * day)).is_empty(), "no VPS on this avatar");
    }

    #[test]
    fn the_window_gets_the_cycle_without_an_avatar_too() {
        let day = 86_400;
        let mut e = ready();
        e.on_server(ServerMsg::Cycle { start: 5, length: 28 * day, fertile: false }, Instant::now());
        assert_eq!(e.preg_view().cycle, None, "Pregnancy is off");
        e.set_integrations(adult(false, true));
        assert_eq!(e.preg_view().cycle, Some((5, 28 * day)), "also when it doesn't set the avatar's fertility");
        e.on_avatar_unloaded();
        assert_eq!(e.preg_view().cycle, Some((5, 28 * day)), "VRChat closed");
        e.on_server(ServerMsg::Cycle { start: 0, length: 0, fertile: false }, Instant::now());
        assert_eq!(e.preg_view().cycle, None, "turned off on the website");
    }

    #[test]
    fn app_parameters_are_never_set_by_viewers() {
        let mut e = ready();
        e.on_avatar(desc_with(&[(SHOCK_BUTTON_PRESS, ParamKind::Bool), (IS_PREGNANT, ParamKind::Bool), (VPS_FERTILE, ParamKind::Bool)]));
        for name in [SHOCK_BUTTON_PRESS, IS_PREGNANT, VPS_FERTILE] {
            let out = e.on_server(ServerMsg::Set { name: name.into(), value: Value::Bool(true) }, Instant::now());
            assert!(!out.iter().any(|a| matches!(a, Action::Osc(_))), "{name}");
        }
    }
}
