//! Stages: from a height, heart rate, arousal or sweat on, a toggle or a preset. A size stage starts and ends by how tall the avatar is, whatever
//! made it so, and gives a toggle back as it was. Someone else never sees or starts one by itself.

use std::collections::BTreeMap;

use nyamote_protocol::rules::is_reserved;

use crate::engine::hold::Who;
use crate::engine::{Action, Engine};
use crate::integrations::{Stage, StageBy, StageDoes, MAX_STAGES};

/// So long past the line, in ms.
const STAYS: i64 = 500;
/// So far back past the line it ends, so it doesn't flicker.
const BACK: f32 = 0.05;

#[derive(Debug, Clone, PartialEq)]
struct Now {
    stage: Stage,
    /// Since when they are back past the line.
    off: Option<i64>,
    /// VRChat has it, since the avatar was put on.
    set: bool,
}

#[derive(Debug, Default)]
pub(super) struct Stages {
    /// By avatar, in the order they started. Another avatar's wait until it is worn again.
    on: BTreeMap<String, Vec<Now>>,
    /// Past the line since then, but not long enough.
    soon: Vec<(Stage, i64)>,
}

impl Stages {
    pub fn forget(&mut self) {
        self.soon.clear();
        self.on.values_mut().flatten().for_each(|n| (n.off, n.set) = (None, false));
    }
}

/// Past the line, and back past it by enough.
fn past(s: &Stage, tall: f32) -> bool {
    if s.up { tall >= s.from } else { tall <= s.from }
}

fn back(s: &Stage, tall: f32) -> bool {
    if s.up { tall < s.from * (1.0 - BACK) } else { tall > s.from * (1.0 + BACK) }
}

impl Engine {
    /// Set it, below what holds it on purpose. False: not now.
    fn stage_set(&mut self, out: &mut Vec<Action>, param: &str, value: f32) -> bool {
        if self.vore_holds(param) || !value.is_finite() {
            return false;
        }
        let Some(a) = self.avatar.as_mut() else { return false };
        if !a.params.get(param).is_some_and(|p| p.access.writable() && !is_reserved(&p.name)) || !a.values.contains_key(param) {
            return false;
        }
        self.holds.set(Who::Stage, a, out, param, |_| value, self.size.wall);
        let shown = a.values[param];
        self.tell_server(vec![(param.to_owned(), shown)]);
        true
    }

    /// Where it is now. Without a monitor or a system on the avatar it is at rest.
    fn stage_now(&self, by: StageBy) -> Option<f32> {
        let percent = |v: Option<f32>| Some(v.unwrap_or(0.0).clamp(0.0, 1.0) * 100.0);
        match by {
            StageBy::Height => self.tall(),
            StageBy::Heart => Some(self.status.integrations.heart_rate.map_or(0.0, f32::from)),
            StageBy::Arousal => percent(self.aroused().or(Some(self.react.close as f32))),
            StageBy::Sweat => percent(self.sweat.live.param.as_ref().and_then(|p| self.avatar_value(p)).map(|v| v.as_f32())),
        }
    }

    fn stage_look(&mut self, out: &mut Vec<Action>, look: i64) {
        if self.status.looks.iter().any(|l| l.id == look) {
            out.extend(self.use_look(look));
        }
    }

    /// Start one. `None`: not now.
    fn stage_start(&mut self, out: &mut Vec<Action>, stage: &Stage) -> Option<Now> {
        match &stage.does {
            StageDoes::Set { param, value } => {
                if !self.stage_set(out, param, *value) {
                    return None;
                }
            }
            StageDoes::Look { look, .. } => {
                if !self.connected || !self.status.looks.iter().any(|l| l.id == *look) {
                    return None;
                }
                self.stage_look(out, *look);
            }
        }
        Some(Now { stage: stage.clone(), off: None, set: true })
    }

    /// End one. False: something else moves it, so it has to wait.
    fn stage_end(&mut self, out: &mut Vec<Action>, n: &Now, before: &[Now], later: &[Now]) -> bool {
        match &n.stage.does {
            StageDoes::Set { param, .. } => {
                let on_it = |l: &Now| match &l.stage.does {
                    StageDoes::Set { param: p, value } if p == param => Some(*value),
                    _ => None,
                };
                // A later one has it, and goes on.
                if later.iter().any(|l| on_it(l).is_some()) {
                    return true;
                }
                let theirs = self.avatar.as_ref().is_some_and(|a| self.holds.lost(Who::Stage, a, param));
                if let Some(value) = before.iter().rev().find_map(on_it) {
                    if !theirs {
                        self.stage_set(out, param, value);
                    }
                } else if let Some(a) = self.avatar.as_mut() {
                    let back = self.holds.back(Who::Stage, a, out, |p| p == param);
                    self.tell_server(back);
                }
            }
            StageDoes::Look { back: Some(look), .. } => {
                if !self.connected {
                    return false;
                }
                self.stage_look(out, *look);
            }
            _ => {}
        }
        true
    }

    pub(super) fn stages_tick(&mut self, out: &mut Vec<Action>) {
        let Some(id) = self.avatar.as_ref().filter(|a| !a.params.is_empty()).map(|a| a.id.clone()) else { return };
        let h = &self.integ.settings.height;
        let mut all: Vec<Stage> = if h.enabled { h.stages.get(&id).into_iter().flatten().filter(|s| s.from.is_finite()).take(MAX_STAGES).cloned().collect() } else { Vec::new() };
        let mut on = self.size.stages.on.remove(&id).unwrap_or_default();
        if all.is_empty() && on.is_empty() {
            return self.size.stages.soon.clear();
        }
        let clock = self.size.clock;
        let is = [StageBy::Height, StageBy::Heart, StageBy::Arousal, StageBy::Sweat].map(|by| self.stage_now(by));
        // The last one first, as they came.
        for i in (0..on.len()).rev() {
            let covered = |n: &Now, later: &[Now]| matches!(&n.stage.does, StageDoes::Set { param, .. } if later.iter().any(|l| matches!(&l.stage.does, StageDoes::Set { param: p, .. } if p == param)));
            let under = covered(&on[i], &on[i + 1..]);
            let n = &mut on[i];
            let gone = !all.contains(&n.stage);
            if !gone {
                let Some(tall) = is[n.stage.by as usize] else { continue };
                if !back(&n.stage, tall) {
                    n.off = None;
                    if under {
                        n.set = true;
                    } else if !n.set {
                        self.stage_again(out, n);
                    }
                    continue;
                }
                if clock - *n.off.get_or_insert(clock) < STAYS {
                    continue;
                }
            }
            if self.stage_end(out, &on[i], &on[..i], &on[i + 1..]) {
                on.remove(i);
            }
        }
        // The nearest line first, on the way up and on the way down.
        all.sort_by(|a, b| if a.up && b.up { a.from.total_cmp(&b.from) } else { b.from.total_cmp(&a.from) });
        let quiet = self.size_paused().is_some();
        for s in all {
            if on.iter().any(|n| n.stage == s) || quiet || !is[s.by as usize].is_some_and(|t| past(&s, t)) {
                self.size.stages.soon.retain(|(w, _)| *w != s);
                continue;
            }
            let soon = &mut self.size.stages.soon;
            let since = match soon.iter().find(|(w, _)| *w == s) {
                Some((_, t)) => *t,
                None => {
                    soon.push((s.clone(), clock));
                    clock
                }
            };
            if clock - since < STAYS {
                continue;
            }
            if let Some(n) = self.stage_start(out, &s) {
                self.size.stages.soon.retain(|(w, _)| *w != s);
                on.push(n);
                if s.by == StageBy::Height {
                    self.kink.book.size.stages = self.kink.book.size.stages.saturating_add(1);
                    self.kink_soon();
                }
            }
        }
        if !on.is_empty() {
            self.size.stages.on.insert(id, on);
        }
    }

    /// The avatar was put on again, still past the line. What it was before stays known.
    fn stage_again(&mut self, out: &mut Vec<Action>, n: &mut Now) {
        n.set = match &n.stage.does {
            StageDoes::Set { param, value } => self.stage_set(out, param, *value),
            StageDoes::Look { look, .. } => {
                if self.connected {
                    self.stage_look(out, *look);
                }
                self.connected
            }
        };
    }

    /// The bridge closes: what it set goes back.
    pub(super) fn stages_end(&mut self, out: &mut Vec<Action>) {
        let Some(id) = self.avatar.as_ref().map(|a| a.id.clone()) else { return };
        let mut on = self.size.stages.on.remove(&id).unwrap_or_default();
        while let Some(n) = on.pop() {
            self.stage_end(out, &n, &on, &[]);
        }
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::rules::{HEIGHT_PARAM, PANEL_LOCK};
    use nyamote_protocol::ParamKind::{Bool, Float, Int};
    use nyamote_protocol::Value;

    use super::super::tests::rig;
    use super::*;
    use crate::engine::tests::{desc_with, AV};
    use crate::engine::OscOut;

    fn set(from: f32, up: bool, param: &str, value: f32) -> Stage {
        Stage { by: StageBy::Height, from, up, does: StageDoes::Set { param: param.into(), value } }
    }

    struct R(Engine, i64);

    fn stages(list: Vec<Stage>) -> R {
        let mut e = rig(|h| h.stages = [(AV.to_string(), list)].into());
        e.on_avatar(desc_with(&[("Shoes", Bool), ("Outfit", Int), ("Glow", Float)]));
        for (n, v) in [("Shoes", Value::Bool(true)), ("Outfit", Value::Int(1)), ("Glow", Value::Float(0.2))] {
            e.on_param(n, v);
        }
        R(e, 1_000_000)
    }

    impl R {
        /// This tall for so long: what went to the avatar.
        fn at(&mut self, tall: f32, ms: i64) -> Vec<(String, f32)> {
            self.0.on_param(HEIGHT_PARAM, Value::Float(tall));
            let mut out = Vec::new();
            for _ in 0..ms / 50 {
                self.1 += 50;
                self.0.size_watch(&mut out, self.1);
            }
            out.into_iter().filter_map(|a| if let Action::Osc(OscOut::Param { name, value }) = a { Some((name, value.as_f32())) } else { None }).collect()
        }
    }

    fn told(list: &[(&str, f32)]) -> Vec<(String, f32)> {
        list.iter().map(|(n, v)| (n.to_string(), *v)).collect()
    }

    #[test]
    fn growing_goes_over_a_stage_on_jackals_size() {
        use super::super::{Send, JACKAL_SCALE};
        let mut r = stages(vec![Stage { by: StageBy::Heart, ..set(120.0, true, JACKAL_SCALE, 9.0) }]);
        r.0.on_avatar(desc_with(&[(JACKAL_SCALE, Int)]));
        r.0.on_param(JACKAL_SCALE, Value::Int(1));
        let is = |r: &R| r.0.avatar.as_ref().unwrap().values[JACKAL_SCALE].as_f32();
        r.0.status.integrations.heart_rate = Some(130);
        r.at(1.6, 1_000);
        assert_eq!(is(&r), 9.0);
        r.0.jackal_send(Send::Preset(3), &mut Vec::new());
        r.0.holds.check(r.0.avatar.as_ref().unwrap());
        r.at(1.6, 3_000);
        assert_eq!(is(&r), 3.0, "the stage keeps off it");
        r.0.status.integrations.heart_rate = Some(80);
        r.at(1.6, 2_000);
        assert_eq!(is(&r), 3.0, "and doesn't take it back at its end");
    }

    #[test]
    fn they_start_and_end_by_height() {
        let mut r = stages(vec![set(10.0, true, "Outfit", 3.0), set(3.0, true, "Shoes", 0.0), set(0.5, false, "Glow", 1.0), set(3.0, true, "Outfit", 2.0)]);
        assert!(r.at(1.6, 2_000).is_empty());
        assert!(r.at(3.1, 400).is_empty(), "only when they stay");
        assert_eq!(r.at(3.1, 600), told(&[("Shoes", 0.0), ("Outfit", 2.0)]));
        // A little back is not back.
        assert!(r.at(2.9, 5_000).is_empty());
        assert_eq!(r.at(12.0, 1_000), told(&[("Outfit", 3.0)]));
        assert_eq!(r.at(5.0, 1_000), told(&[("Outfit", 2.0)]));
        assert_eq!(r.at(0.4, 1_500), told(&[("Outfit", 1.0), ("Shoes", 1.0), ("Glow", 1.0)]));
        assert_eq!(r.at(1.6, 1_000), told(&[("Glow", 0.2)]));
        assert_eq!(r.0.kink.book.size.stages, 4);
    }

    #[test]
    fn a_blush_by_the_heart() {
        let mut r = stages(vec![Stage { by: StageBy::Heart, ..set(120.0, true, "Glow", 0.9) }]);
        r.0.status.integrations.heart_rate = Some(110);
        assert!(r.at(50.0, 2_000).is_empty(), "not by the height");
        r.0.status.integrations.heart_rate = Some(130);
        assert_eq!(r.at(1.6, 1_000), told(&[("Glow", 0.9)]));
        assert!(r.0.in_use("Glow") && r.0.kink.book.size.stages == 0);
        // The monitor is gone.
        r.0.status.integrations.heart_rate = None;
        assert_eq!(r.at(1.6, 1_000), told(&[("Glow", 0.2)]));
        let old: Stage = serde_json::from_str(r#"{"from":3,"up":true,"does":{"do":"set","param":"x","value":1}}"#).unwrap();
        assert_eq!(old.by, StageBy::Height);
    }

    #[test]
    fn the_wearers_own_change_stays() {
        let mut r = stages(vec![set(3.0, true, "Outfit", 2.0)]);
        r.at(4.0, 1_000);
        r.0.on_param("Outfit", Value::Int(7));
        assert!(r.at(4.0, 3_000).is_empty() && r.at(1.6, 2_000).is_empty());
    }

    #[test]
    fn removed_closed_or_turned_off_gives_it_back() {
        let list = vec![set(3.0, true, "Outfit", 2.0), set(5.0, true, "Outfit", 3.0)];
        let mut r = stages(list.clone());
        r.at(9.0, 1_000);
        // The lower one goes first; the other gives back what was there before both.
        let mut s = r.0.integrations().clone();
        s.height.stages.get_mut(AV).unwrap().remove(0);
        r.0.set_integrations(s.clone());
        assert!(r.at(9.0, 200).is_empty());
        s.height.enabled = false;
        r.0.set_integrations(s);
        assert_eq!(r.at(9.0, 200), told(&[("Outfit", 1.0)]));

        let mut r = stages(list);
        r.at(9.0, 1_000);
        let mut out = Vec::new();
        r.0.size_end(&mut out);
        let last = out.iter().rev().find_map(|a| if let Action::Osc(OscOut::Param { value, .. }) = a { Some(*value) } else { None });
        assert_eq!(last, Some(Value::Int(1)));
    }

    #[test]
    fn nothing_new_while_safe_or_locked_or_held() {
        let mut r = stages(vec![set(3.0, true, "Shoes", 0.0), set(3.0, true, PANEL_LOCK, 1.0), set(3.0, true, "Missing", 1.0)]);
        r.0.set_safe_mode(true);
        assert!(r.at(4.0, 2_000).is_empty());
        r.0.set_safe_mode(false);
        r.0.on_param(PANEL_LOCK, Value::Bool(true));
        assert!(r.at(4.0, 2_000).is_empty());
        r.0.on_param(PANEL_LOCK, Value::Bool(false));
        let mut s = r.0.integrations().clone();
        s.adult.kink.enabled = true;
        (s.adult.kink.milk.on, s.adult.kink.milk.leak) = (true, true);
        r.0.set_integrations(s);
        r.0.kink_hold_it("Shoes", 1.0, 0);
        r.0.sps_tick(r.1);
        assert!(r.at(4.0, 2_000).is_empty());
    }

    #[test]
    fn another_avatar_waits_for_its_own() {
        let mut r = stages(vec![set(3.0, true, "Shoes", 0.0)]);
        r.at(4.0, 1_000);
        r.0.on_avatar_change("avtr_other".into());
        assert!(r.at(1.6, 1_000).is_empty());
        r.0.on_avatar_change(AV.into());
        r.0.on_avatar(desc_with(&[("Shoes", Bool)]));
        r.0.on_param("Shoes", Value::Bool(false));
        assert_eq!(r.at(1.6, 1_000), told(&[("Shoes", 1.0)]));
    }

    #[test]
    fn a_preset_and_the_one_for_the_way_back() {
        use nyamote_protocol::bridge::BridgeMsg;
        let mut r = stages(vec![Stage { by: StageBy::Height, from: 3.0, up: true, does: StageDoes::Look { look: 5, back: Some(6) } }]);
        r.0.status.looks = [5, 6].map(|id| nyamote_protocol::bridge::LookInfo { id, name: "x".into(), panel: "p".into() }).to_vec();
        for (tall, look) in [(4.0, 5), (1.6, 6)] {
            r.0.on_param(HEIGHT_PARAM, Value::Float(tall));
            let mut out = Vec::new();
            for _ in 0..40 {
                r.1 += 50;
                r.0.size_watch(&mut out, r.1);
            }
            let used: Vec<i64> = out.iter().filter_map(|a| if let Action::Server(BridgeMsg::UseLook { look }) = a { Some(*look) } else { None }).collect();
            assert_eq!(used, [look]);
        }
    }
}
