//! The avatar worn last, for the window while none is worn: VRChat is closed, or the PC was restarted. Only to look at
//! and to set things up. Nothing here reaches VRChat, the server or viewers: for those there is no avatar.

use serde::Serialize;

use nyamote_protocol::oscquery::AvatarDesc;
use nyamote_protocol::ParamInfo;

use super::{Action, Avatar, BlockedParam, Engine, LiveIntegrations};
use crate::seen::LastAvatar;

/// What the window shows of it, as [`super::Status`] does for the one worn now.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct LastView {
    pub id: String,
    pub name: Option<String>,
    pub param_count: usize,
    pub systems: Vec<&'static str>,
    pub blocked: Vec<BlockedParam>,
}

#[derive(Default)]
pub(super) struct Last {
    pub avatar: Option<LastAvatar>,
    /// Worked out while no avatar is worn.
    view: Option<LastView>,
    found: Option<Box<LiveIntegrations>>,
}

impl Engine {
    /// From the file.
    pub fn set_last(&mut self, last: Option<LastAvatar>) {
        self.last.avatar = last;
        self.refresh_last();
    }

    /// VRChat described the avatar worn now.
    pub(super) fn remember_avatar(&mut self, out: &mut Vec<Action>) {
        let Some(a) = &self.avatar else { return };
        let new = LastAvatar { id: a.id.clone(), name: a.name.clone(), params: a.params.values().map(|p| ParamInfo { value: None, ..p.clone() }).collect() };
        // Without parameters nothing described it this time: what is known of the same one stays.
        if self.last.avatar.as_ref().is_some_and(|l| *l == new || (new.params.is_empty() && l.id == new.id)) {
            return;
        }
        out.push(Action::SaveLast(Box::new(new.clone())));
        self.last.avatar = Some(new);
    }

    /// The avatar came off, or the settings changed.
    pub(super) fn refresh_last(&mut self) {
        (self.last.view, self.last.found) = (None, None);
        let Some(l) = self.last.avatar.as_ref().filter(|_| self.avatar.is_none()) else { return };
        // What the integrations find on it: another engine puts it on, which is connected to nothing. What that one
        // wants to do is thrown away.
        let mut other = Engine::new("", false);
        let _ = other.set_integrations(self.integ.settings.clone());
        let _ = other.on_avatar(AvatarDesc { id: Some(l.id.clone()), name: l.name.clone(), params: l.params.clone() });
        let _ = other.sps_tick(1_000_000);
        self.last.found = Some(Box::new(other.status().integrations));
        self.list_last();
    }

    /// Its parameters by the blocklists of now.
    pub(super) fn list_last(&mut self) {
        let Some(l) = self.last.avatar.as_ref().filter(|_| self.avatar.is_none()) else { return };
        let (param_count, systems, blocked) = self.lists_of(&l.params);
        self.last.view = Some(LastView { id: l.id.clone(), name: l.name.clone(), param_count, systems, blocked });
    }

    /// Fills in what was found on it. What happens live stays as it is without an avatar.
    pub(super) fn show_last(&self, live: &mut LiveIntegrations) -> Option<LastView> {
        let view = self.last.view.clone().filter(|_| self.avatar.is_none())?;
        if let Some(f) = &self.last.found {
            live.preg.sockets = f.preg.sockets;
            live.preg.holes = f.preg.holes.clone();
            live.body.pussy = f.body.pussy;
            live.body.holes = f.body.holes.clone();
            live.body.cocks = f.body.cocks.clone();
            live.sps.zones = f.sps.zones;
            live.sps.effect = f.sps.effect.clone();
            live.sps.erect = f.sps.erect.clone();
            live.sps.throb = f.sps.throb.clone();
            live.sps.condom = f.sps.condom.clone();
            live.vore.found = f.vore.found.clone();
            live.vore.me_sensor = f.vore.me_sensor.clone();
            for w in &mut live.vore.ways {
                if let Some(o) = f.vore.ways.iter().find(|o| o.kind == w.kind) {
                    (w.slider, w.sensor, w.system, w.tell) = (o.slider.clone(), o.sensor.clone(), o.system, o.tell.clone());
                }
            }
            for p in &mut live.kink.swell {
                p.slider = f.kink.swell.iter().find(|o| o.part == p.part).and_then(|o| o.slider.clone());
            }
            live.kink.marks_on = f.kink.marks_on.clone();
            live.kink.leak_milk = f.kink.leak_milk.clone();
            live.kink.leak_heat = f.kink.leak_heat.clone();
            live.kink.milk_with = f.kink.milk_with.clone();
            live.kink.finds = f.kink.finds.clone();
            (live.robot.robot, live.robot.light, live.robot.color) = (f.robot.robot, f.robot.light.clone(), f.robot.color.clone());
            (live.height.jackal, live.height.jackal_speed, live.height.jackal_fine) = (f.height.jackal, f.height.jackal_speed, f.height.jackal_fine);
        }
        Some(view)
    }

    /// The parameters of the avatar worn now, or last.
    pub(super) fn known_params(&self) -> Vec<&ParamInfo> {
        match (&self.avatar, &self.last.avatar) {
            (Some(Avatar { params, .. }), _) => params.values().collect(),
            (None, Some(l)) => l.params.iter().collect(),
            _ => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::bridge::BridgeMsg;
    use nyamote_protocol::ParamKind;

    use super::super::tests::{desc_with, ready};
    use super::*;
    use crate::integrations::IntegrationSettings;

    const PARAMS: &[(&str, ParamKind)] = &[
        ("OGB/Orf/Front/PenOthers", ParamKind::Float),
        ("OGB/Pen/Cock/PenOthers", ParamKind::Float),
        ("Belly Size", ParamKind::Float),
        ("Hat", ParamKind::Bool),
        ("FT/v2/JawOpen", ParamKind::Float),
    ];

    fn settings() -> IntegrationSettings {
        let mut s = IntegrationSettings::default();
        s.adult.sps.enabled = true;
        s.adult.vore.enabled = true;
        s.adult.vore.oral.on = true;
        s.adult.kink.enabled = true;
        s.adult.kink.swell.on = true;
        s
    }

    fn saved(out: &[Action]) -> Vec<LastAvatar> {
        out.iter().filter_map(|a| if let Action::SaveLast(l) = a { Some((**l).clone()) } else { None }).collect()
    }

    #[test]
    fn the_last_avatar_stays_for_the_window_only() {
        let mut e = ready();
        e.set_integrations(settings());
        let desc = desc_with(PARAMS);
        let id = desc.id.clone();
        let out = e.on_avatar(desc.clone());
        assert_eq!(saved(&out).len(), 1);
        assert!(saved(&e.on_avatar(desc)).is_empty(), "nothing new to write");
        assert!(e.status().last_avatar.is_none(), "it is worn");
        let _ = e.sps_tick(1000);
        let worn = e.status();

        let gone = e.on_avatar_unloaded();
        assert!(gone.contains(&Action::Server(BridgeMsg::AvatarUnload)));
        let _ = e.sps_tick(2000);
        let s = e.status();
        assert_eq!((s.avatar_id, s.param_count, s.blocked.len()), (None, 0, 0));
        let last = s.last_avatar.unwrap();
        assert_eq!((Some(last.id), last.param_count, last.systems, last.blocked), (id, worn.param_count, worn.systems, worn.blocked));
        let (l, w) = (&s.integrations, &worn.integrations);
        assert_eq!((l.sps.zones, &l.body.holes), (2, &vec![("Front".to_owned(), false)]));
        assert!(w.vore.ways[0].slider.is_some());
        assert_eq!(l.vore.ways[0].slider, w.vore.ways[0].slider);
        assert_eq!(l.kink.swell.iter().map(|p| p.slider.clone()).collect::<Vec<_>>(), w.kink.swell.iter().map(|p| p.slider.clone()).collect::<Vec<_>>());
        assert_eq!(e.pick_params().len(), PARAMS.len());

        // Nothing goes to VRChat or tells the server of an avatar, whatever is changed meanwhile.
        let mut out = e.set_integrations(settings());
        for n in 0..50 {
            out.extend(e.sps_tick(3000 + n * 50).0);
        }
        out.extend(e.on_connected());
        assert!(!out.iter().any(|a| matches!(a, Action::Osc(_) | Action::Server(BridgeMsg::Avatar { .. } | BridgeMsg::Params { .. }))), "{out:?}");
    }

    #[test]
    fn after_a_restart_and_with_another_avatar() {
        let mut e = ready();
        e.set_integrations(settings());
        let first = saved(&e.on_avatar(desc_with(PARAMS))).remove(0);

        let mut e = Engine::new("1.0.0", false);
        e.set_last(Some(first.clone()));
        e.set_integrations(settings());
        assert_eq!((e.status().last_avatar.unwrap().id, e.status().avatar_id), (first.id.clone(), None));
        assert_eq!(e.status().integrations.body.holes.len(), 1);
        // The next one is loading: nothing of the old one is left.
        let _ = e.on_avatar_change("avtr_other".into());
        let s = e.status();
        assert_eq!((s.avatar_id.as_deref(), s.last_avatar, s.integrations.body.holes.len()), (Some("avtr_other"), None, 0));
        assert!(e.pick_params().is_empty());
        // Only its id is known: it is the last one worn, without parameters.
        let out = e.on_avatar(AvatarDesc { id: Some("avtr_other".into()), ..AvatarDesc::default() });
        assert_eq!(saved(&out).len(), 1);
        let _ = e.on_avatar_unloaded();
        assert_eq!(e.status().last_avatar.map(|l| (l.id, l.param_count)), Some(("avtr_other".into(), 0)));
        // The same one, not described this time: what is known stays.
        let _ = e.on_avatar(desc_with(PARAMS));
        assert!(saved(&e.on_avatar(AvatarDesc { id: Some(first.id.clone()), ..AvatarDesc::default() })).is_empty());
        let _ = e.on_avatar_unloaded();
        assert!(e.status().last_avatar.unwrap().param_count > 0);
    }

    #[test]
    fn a_picked_hole_is_a_pussy_for_the_stats_only() {
        let mut e = ready();
        let mut s = settings();
        s.adult.pregnancy.enabled = true;
        e.set_integrations(s.clone());
        let desc = desc_with(PARAMS);
        let id = desc.id.clone().unwrap();
        let _ = e.on_avatar(desc);
        let mut now = 1_790_000_000_000;
        let mut thrust = |e: &mut Engine| for i in 0..200 {
            now += 50;
            let v = if i % 20 < 10 { 0.9 } else { 0.2 };
            let _ = e.on_param("OGB/Orf/Front/PenOthers", nyamote_protocol::Value::Float(v));
            let _ = e.sps_tick(now);
        };
        thrust(&mut e);
        let total = |e: &Engine| e.sps_view(1_790_000_100_000).pussy.total.thrusts;
        assert_eq!((total(&e), e.body_view().pussy), (0, false));
        let counts = e.preg_view().holes[0].counts;
        s.adult.bodies.insert(id, crate::species::Body { pussy: ["Front".to_owned()].into(), ..Default::default() });
        e.set_integrations(s);
        assert!(total(&e) > 5, "what was there before counts too");
        assert_eq!((e.body_view().pussy, e.body_view().holes), (true, vec![("Front".to_owned(), true)]));
        assert_eq!(e.preg_view().holes[0].counts, counts, "the pregnancy has its own picks");
    }
}
