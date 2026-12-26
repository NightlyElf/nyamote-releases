//! The other way around: the wearer is inside someone. Told by a sensor on their own avatar (the prey
//! attachment of Killer Kobold's Vore System, our own name, or one they picked), or by the wearer. When only
//! Avatar Comms says how digestion goes, the wearer can have it shown on that attachment too.

use nyamote_protocol::bridge::{VoreEaten, VoreStage};
#[cfg(test)]
use nyamote_protocol::bridge::VoreKind;
use nyamote_protocol::value::ParamKind;

use super::{plain, time, Action, Engine, LOAD_GRACE};
use crate::integrations::xsoverlay::Topic;
use crate::vore::{own_eaten, End};

/// Someone who only brushes past doesn't eat anyone.
const IN_AFTER: i64 = 2_000;
/// The sensor can lose them for a moment, or the avatar loads again.
const OUT_AFTER: i64 = 5_000;
/// What Avatar Comms tells, as the stages of the attachment.
const SHOW_AT: [u8; 3] = [1, 50, 75];
const END_FOR: i64 = 10_000;
/// What the prey attachment feels while its wearer is digested, and how far that is.
const DIGEST: [(&str, u8); 3] = [("StartDigestion", 30), ("MidDigestion", 60), ("LateDigestion", 90)];

#[derive(Debug, Default)]
pub(super) struct Eaten {
    pub sensor: Option<String>,
    digest: [Option<String>; 3],
    digested: Option<String>,
    /// The wearer's own yes to digestion, and to the end of it, on the attachment.
    allow: Option<String>,
    allow_end: Option<String>,
    on_since: Option<i64>,
    off_since: Option<i64>,
    /// It is over, but the sensor is still on.
    done: bool,
    /// The attachment itself, whatever the sensor is.
    prey: Option<PreyThing>,
    /// The end shows since then.
    end_at: Option<i64>,
    /// What we turned on, by avatar.
    ours: Vec<(String, String)>,
}

#[derive(Debug, Clone)]
struct PreyThing {
    sensor: String,
    stages: [String; 3],
    /// With the wearer's yes to it.
    allow: String,
    end: Option<(String, String)>,
}

impl Eaten {
    pub fn shows(&self) -> bool {
        self.prey.is_some()
    }
}

impl Engine {
    pub(super) fn refresh_eaten(&mut self) {
        let cfg = &self.vore_cfg().eaten;
        let mut e = Eaten { on_since: self.vore.eaten.on_since, off_since: self.vore.eaten.off_since, done: self.vore.eaten.done, end_at: self.vore.eaten.end_at, ours: self.vore.eaten.ours.clone(), ..Eaten::default() };
        if let Some(a) = self.avatar.as_ref().filter(|_| self.vore_cfg().enabled && cfg.on) {
            let named = |n: &str| a.params.get(n).or_else(|| a.params.values().find(|p| plain(&p.name) == plain(n)));
            let toggle = |n: &str| named(n).filter(|p| p.kind == ParamKind::Bool).map(|p| p.name.clone());
            let ours = |n: &str| toggle(n).filter(|n| named(n).is_some_and(|p| p.access.writable()));
            let prey = || {
                let end = ours("Digested").zip(toggle("AllowFatal"));
                Some(PreyThing { sensor: toggle("GetVored")?, stages: [ours(DIGEST[0].0)?, ours(DIGEST[1].0)?, ours(DIGEST[2].0)?], allow: toggle("AllowDigestion")?, end })
            };
            e.prey = prey();
            e.sensor = match cfg.sensor.trim() {
                "" => toggle(&own_eaten()).or_else(|| toggle("GetVored")),
                picked => named(picked).map(|p| p.name.clone()),
            };
            if e.sensor.as_deref().is_some_and(|n| plain(n) == "GetVored") {
                e.digest = DIGEST.map(|(n, _)| toggle(n));
                (e.digested, e.allow, e.allow_end) = (toggle("Digested"), toggle("AllowDigestion"), toggle("AllowFatal"));
            }
        }
        self.vore.eaten = e;
    }

    /// True when the book changed.
    pub(super) fn eaten_tick(&mut self, out: &mut Vec<Action>, now: i64) -> bool {
        let on = |n: &Option<String>| n.as_ref().and_then(|n| self.avatar_value(n)).is_some_and(|v| v.as_f32() > 0.5);
        let e = &self.vore.eaten;
        let felt = on(&e.sensor);
        // What we show there ourselves says nothing.
        let told = e.ours.is_empty();
        // Nothing is said about it: then it is allowed.
        let may = |n: &Option<String>| n.is_none() || on(n);
        let digest = if told && may(&e.allow) { DIGEST.iter().zip(&e.digest).filter(|(_, n)| on(n)).map(|(d, _)| d.1).max().unwrap_or(0) } else { 0 };
        let gone = told && may(&e.allow) && may(&e.allow_end) && on(&e.digested);

        let e = &mut self.vore.eaten;
        if felt {
            e.off_since = None;
            e.on_since.get_or_insert(now);
        } else {
            e.on_since = None;
            e.off_since.get_or_insert(now);
        }
        let out_now = e.off_since.is_some_and(|t| now - t >= OUT_AFTER);
        if out_now {
            e.done = false;
        }
        let in_now = !e.done && e.on_since.is_some_and(|t| now - t >= IN_AFTER);
        let wanted = self.vore_cfg().eaten.on;
        let Some(me) = &mut self.vore.book.me else {
            if !in_now {
                return false;
            }
            self.vore.book.go_in("", None, true, now);
            self.vr(out, Topic::Vore, 5, "You got eaten", "You are inside someone.");
            return true;
        };
        // The wearer said so themself, but now it is felt too.
        let mut changed = false;
        if felt && !me.sensor {
            (me.sensor, changed) = (true, true);
        }
        if felt && gone {
            let at = me.at;
            self.vore.eaten.done = true;
            self.vore.book.go_out(End::Digested, now);
            self.vr(out, Topic::Vore, 5, "You were digested", format!("It took {}.", time(now - at)));
            return true;
        }
        if me.sensor && (out_now || !wanted) {
            self.vore.book.go_out(End::Out, now);
            self.vr(out, Topic::Vore, 5, "You got out", "");
            return true;
        }
        if digest > me.digest {
            let first = me.digest == 0;
            me.digest = digest;
            if first {
                self.vr(out, Topic::Vore, 5, "You are being digested", "");
            }
            return true;
        }
        changed
    }

    /// Digestion as Avatar Comms tells it, on PreyThing: one stage at a time, and the end for a moment. Each only
    /// with the wearer's yes in PreyThing's own menu, and not while its own sensor feels a system that does it.
    pub(super) fn eaten_show(&mut self, out: &mut Vec<Action>, stop: bool) {
        let now = self.vore.now;
        let Some(avatar) = self.avatar.as_ref().map(|a| a.id.clone()) else { return };
        let on = |n: &String| self.avatar_value(n).is_some_and(|v| v.as_f32() > 0.5);
        let e = &self.vore.eaten;
        let ready = self.vore.loaded_at.is_some_and(|t| now - t >= LOAD_GRACE);
        let open = !stop && ready && self.vore_cfg().eaten.prey_thing && !self.safe_mode && self.safety == 0;
        let prey = e.prey.as_ref().filter(|p| open && on(&p.allow) && !on(&p.sensor));
        let me = self.vore.book.me.as_ref();
        let held = self.nearby.live.held;
        let showed = e.ours.iter().any(|o| o.0 == avatar);
        let ended = me.is_none() && showed && self.vore.book.me_past.back().is_some_and(|p| p.end == End::Digested);
        let end_at = e.end_at.or(ended.then_some(now)).filter(|t| me.is_none() && now - t < END_FOR);
        let want = prey.and_then(|p| match me {
            Some(me) if held => SHOW_AT.iter().rposition(|at| me.digest >= *at).map(|i| p.stages[i].clone()),
            None if end_at.is_some() => p.end.as_ref().filter(|(_, allow)| on(allow)).map(|(end, _)| end.clone()),
            _ => None,
        });
        if want.is_none() && !showed {
            self.vore.eaten.end_at = None;
            return;
        }
        self.vore.eaten.end_at = end_at.filter(|_| want.is_some());
        // What was left on when the avatar changed waits until it is worn again.
        if !ready && !stop {
            return;
        }
        let (mine, mut ours): (Vec<_>, Vec<_>) = std::mem::take(&mut self.vore.eaten.ours).into_iter().partition(|o| o.0 == avatar && Some(&o.1) != want.as_ref());
        for (_, name) in mine {
            self.vore_set(out, &name, false);
        }
        if let Some(name) = want {
            if !ours.iter().any(|o| o.0 == avatar) {
                self.vore_set(out, &name, true);
                ours.push((avatar, name));
            }
        }
        self.vore.eaten.ours = ours;
    }

    /// The wearer says that it is over. The sensor may still be on.
    pub(super) fn eaten_over(&mut self) {
        self.vore.eaten.done = self.vore.eaten.on_since.is_some();
    }

    /// For the panels: without who.
    pub(super) fn eaten_shown(&self) -> Option<VoreEaten> {
        let me = self.vore.book.me.as_ref().filter(|_| self.vore_cfg().eaten.show)?;
        Some(VoreEaten { stage: if me.digest > 0 { VoreStage::Digest } else { VoreStage::Held }, pct: me.digest })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{sent, Rig};
    use super::super::VoreCmd;
    use super::*;
    use nyamote_protocol::value::{ParamKind::Bool, Value};

    /// The prey attachment, as VRCFury uploads it: only some names stay.
    const PREY: &[(&str, ParamKind)] = &[
        ("GetVored", Bool),
        ("VF4_StartDigestion", Bool),
        ("VF4_LateDigestion", Bool),
        ("VF4_Digested", Bool),
        ("VF4_AllowDigestion", Bool),
        ("VF4_AllowFatal", Bool),
    ];

    fn set(r: &mut Rig, name: &str, on: bool, secs: i64) {
        r.e.on_param(name, Value::Bool(on));
        r.run(secs);
    }

    fn me(r: &Rig) -> Option<u8> {
        r.e.vore.book.me.as_ref().map(|m| m.digest)
    }

    #[test]
    fn follows_the_prey_attachment() {
        let mut r = Rig::on(PREY, |_| ());
        set(&mut r, "GetVored", true, 1);
        set(&mut r, "GetVored", false, 1);
        assert_eq!(me(&r), None, "only brushed past");
        set(&mut r, "GetVored", true, 3);
        assert_eq!(me(&r), Some(0));
        set(&mut r, "GetVored", false, 3);
        set(&mut r, "GetVored", true, 1);
        assert_eq!((me(&r), r.e.vore.book.me_sum.eaten), (Some(0), 1), "lost for a moment");
        // They didn't allow it, whatever the other says.
        set(&mut r, "VF4_StartDigestion", true, 1);
        set(&mut r, "VF4_Digested", true, 1);
        assert_eq!(me(&r), Some(0));
        set(&mut r, "VF4_AllowDigestion", true, 1);
        assert_eq!(me(&r), Some(30));
        set(&mut r, "VF4_StartDigestion", false, 1);
        assert_eq!(me(&r), Some(30), "it doesn't go back");
        set(&mut r, "VF4_LateDigestion", true, 1);
        assert_eq!(me(&r), Some(90));
        set(&mut r, "VF4_AllowFatal", true, 5);
        assert_eq!(me(&r), None);
        let s = r.e.vore.book.me_sum;
        assert_eq!((s.eaten, s.digested, s.out), (1, 1, 0), "not again while the sensor is still on");
        set(&mut r, "VF4_Digested", false, 0);
        set(&mut r, "GetVored", false, 6);
        set(&mut r, "GetVored", true, 3);
        set(&mut r, "GetVored", false, 6);
        let s = r.e.vore.book.me_sum;
        assert_eq!((s.eaten, s.digested, s.out), (2, 1, 1));
    }

    #[test]
    fn where_the_wearer_melted_earns_its_own() {
        let mut r = Rig::on(&[("Hat", Bool)], |_| ());
        let got = |r: &Rig, id: &str| r.e.vore.book.awards.contains_key(id);
        // Let out, or melted without saying where: neither.
        r.e.vore_command(VoreCmd::In { name: String::new(), kind: Some(VoreKind::Cock) });
        r.e.vore_command(VoreCmd::Left);
        r.e.vore_command(VoreCmd::In { name: String::new(), kind: None });
        r.e.vore_command(VoreCmd::Melted);
        assert!(got(&r, "me_gone") && !got(&r, "me_cum") && !got(&r, "me_milk"));
        // Said later, while still inside.
        r.e.vore_command(VoreCmd::In { name: String::new(), kind: None });
        r.e.vore_command(VoreCmd::Where { kind: Some(VoreKind::Cock) });
        r.e.vore_command(VoreCmd::Melted);
        assert!(got(&r, "me_cum") && !got(&r, "me_milk"));
        r.e.vore_command(VoreCmd::Melted);
        assert_eq!((r.e.vore.book.me_sum.digested, r.e.vore.book.me_past.back().unwrap().kind), (2, Some(VoreKind::Cock)));
    }

    #[test]
    fn the_wearer_can_say_it_and_nothing_goes_to_the_avatar() {
        let mut r = Rig::on(&[("Hat", Bool)], |_| ());
        r.e.vore_command(VoreCmd::In { name: " Luna\n".into(), kind: None });
        let out = r.run(60);
        assert_eq!(r.e.vore.book.me.as_ref().unwrap().name, "Luna");
        assert!(sent(&out, "Hat").is_empty() && !out.iter().any(|a| matches!(a, Action::Osc(_))));
        r.e.vore_command(VoreCmd::Left);
        r.run(1);
        assert_eq!((r.e.vore.book.me_past[0].name.as_str(), r.e.vore.book.me_past[0].end), ("Luna", End::Out));
        r.e.vore_command(VoreCmd::In { name: String::new(), kind: None });
        r.e.vore_command(VoreCmd::NotIn);
        assert_eq!((&r.e.vore.book.me, r.e.vore.book.me_sum.eaten), (&None, 1));

        // Getting out by hand holds while the sensor is still on.
        let mut r = Rig::on(PREY, |_| ());
        set(&mut r, "GetVored", true, 3);
        r.e.vore_command(VoreCmd::Left);
        r.run(10);
        assert_eq!(me(&r), None);
    }

    #[test]
    fn panels_see_it_without_a_name_and_only_when_shown() {
        for show in [true, false] {
            let mut r = Rig::on(PREY, |v| v.eaten.show = show);
            r.e.set_sharing(true, nyamote_protocol::bridge::StopReason::Wearer);
            r.e.vore_command(VoreCmd::In { name: "Luna".into(), kind: None });
            let out = r.run(3);
            let last = out.iter().rev().find_map(|a| match a { Action::Server(m @ nyamote_protocol::bridge::BridgeMsg::Vore { status: Some(s) }) => Some((serde_json::to_string(m).unwrap(), s.eaten)), _ => None });
            assert_eq!(last.as_ref().and_then(|l| l.1).is_some(), show);
            assert!(!last.is_some_and(|l| l.0.contains("Luna")));
        }
        let mut r = Rig::on(PREY, |v| v.eaten.on = false);
        set(&mut r, "GetVored", true, 5);
        assert_eq!(me(&r), None);
    }
}
