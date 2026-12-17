//! The VRC Shock Button and Pregnancy-OSC: when they show on the panel, and when a viewer's press may
//! reach the button. Nyamote never sets their other parameters.

use std::time::{Duration, Instant};

use nyamote_protocol::bridge::{BridgeMsg, Pregnancy};
use nyamote_protocol::rules::{PREGNANCY_PARAMS, SHOCK_BUTTON_PRESS};
use nyamote_protocol::Value;

use super::{Action, Engine};
use crate::integrations::apps::OtherApps;
use crate::integrations::{MAX_BUTTON_COOLDOWN_S, MIN_BUTTON_COOLDOWN_S};

/// The avatar parameters Pregnancy-OSC writes.
const IS_PREGNANT: &str = "IsPregnant";
const CHILD_COUNT: &str = "ChildCount";
const GESTATION: &str = "Gestation";

impl Engine {
    fn avatar_has(&self, name: &str) -> bool {
        self.avatar.as_ref().is_some_and(|a| a.params.contains_key(name))
    }

    fn avatar_value(&self, name: &str) -> Option<Value> {
        self.avatar.as_ref().and_then(|a| a.values.get(name).copied())
    }

    /// The wearer allows it, the app runs and the avatar has the button.
    pub(super) fn shock_button_ready(&self) -> bool {
        self.integ.settings.shock_button_on() && self.status.integrations.apps.shock_button && self.avatar_has(SHOCK_BUTTON_PRESS)
    }

    /// The wearer shows it, the app runs and the avatar has its parameters.
    pub(super) fn pregnancy_ready(&self) -> bool {
        self.integ.settings.pregnancy_on() && self.status.integrations.apps.pregnancy && self.avatar_has(IS_PREGNANT)
    }

    fn pregnancy_status(&self) -> Option<Pregnancy> {
        if !self.pregnancy_ready() {
            return None;
        }
        let num = |n| self.avatar_value(n).map(|v| v.as_f32()).filter(|v| v.is_finite()).unwrap_or(0.0);
        Some(Pregnancy {
            pregnant: num(IS_PREGNANT) != 0.0,
            progress: (num(GESTATION).clamp(0.0, 1.0) * 100.0).round() as u8,
            children: num(CHILD_COUNT).clamp(0.0, 255.0) as u8,
        })
    }

    /// After anything that may show, hide or change the button or the status card.
    pub(super) fn push_apps(&mut self, out: &mut Vec<Action>) {
        self.push_integrations(out);
        let now = self.pregnancy_status();
        if now != self.status.integrations.pregnancy {
            self.status.integrations.pregnancy = now;
            self.server(out, BridgeMsg::Pregnancy { status: now });
        }
    }

    pub(super) fn on_apps(&mut self, apps: OtherApps, out: &mut Vec<Action>) {
        self.status.integrations.apps = apps;
        self.push_apps(out);
        out.extend(self.drive_leash());
    }

    pub(super) fn on_app_param(&mut self, name: &str, out: &mut Vec<Action>) {
        if PREGNANCY_PARAMS.contains(&name) {
            self.push_apps(out);
        }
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
        vec![Action::PressShockButton]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tests::{desc_with, ready};
    use crate::integrations::{Event, IntegrationSettings};
    use nyamote_protocol::bridge::{IntegrationState, ServerMsg};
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
            Action::Server(BridgeMsg::Pregnancy { status }) => Some(*status),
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
        assert_eq!(pregnancy(&out), Some(Some(Pregnancy { pregnant: false, progress: 0, children: 0 })));
        assert!(sent_state(&out).is_some_and(|s| s.pregnancy));
        e.on_param(IS_PREGNANT, Value::Bool(true));
        let out = e.on_param(GESTATION, Value::Float(0.426));
        assert_eq!(pregnancy(&out), Some(Some(Pregnancy { pregnant: true, progress: 43, children: 0 })));
        assert!(pregnancy(&e.on_param(GESTATION, Value::Float(0.428))).is_none(), "same percent, nothing sent");
        let out = e.on_integration(Event::Apps(OtherApps::default()), Instant::now());
        assert_eq!(pregnancy(&out), Some(None));
    }

    #[test]
    fn app_parameters_are_never_set_by_viewers() {
        let mut e = ready();
        e.on_avatar(desc_with(&[(SHOCK_BUTTON_PRESS, ParamKind::Bool), (IS_PREGNANT, ParamKind::Bool)]));
        for name in [SHOCK_BUTTON_PRESS, IS_PREGNANT] {
            let out = e.on_server(ServerMsg::Set { name: name.into(), value: Value::Bool(true) }, Instant::now());
            assert!(!out.iter().any(|a| matches!(a, Action::Osc(_))), "{name}");
        }
    }
}
