//! What the wearer is on the avatar they wear: their pick, or what the names on the avatar suggest.

use serde::Serialize;

use nyamote_protocol::bridge::{PregnancySource, VoreKind};

use super::{plain, Action, Engine};
use crate::depth::{self, Zone, ZoneKind};
use crate::seen::{Book, Seen};
use crate::pregnancy::{anal, feet, vaginal};
use crate::shape::{is_cock, Build, Part, PartSize};
use crate::species::{self, Body, Hint, Species, Wear};

/// A cock on the avatar: what the wearer said about it, and whether it is on as far as the bridge noticed.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct CockSeen {
    pub name: String,
    pub set: Option<Wear>,
    pub on: Option<bool>,
}

/// What the window shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BodyLive {
    pub species: Species,
    /// The avatar all this is about, worn now or last, and the species picked for it.
    pub who: Option<(String, Option<Species>)>,
    /// They have a cock: by the figure picked, or found on the avatar.
    pub cock: bool,
    /// And whether they have a pussy, in the same way.
    pub pussy: bool,
    /// The holes on the avatar whose name doesn't say pussy or ass, and whether the wearer says it's a pussy.
    pub holes: Vec<(String, bool)>,
    /// The plugs on the avatar that are a cock.
    pub cocks: Vec<CockSeen>,
    /// The other plugs, by a name that says something else.
    pub plugs: Vec<String>,
    /// What the avatar has, for an automatic figure.
    pub found: Build,
    /// They leave eggs in others.
    pub eggs: bool,
    /// The slider for the size of the balls, and where it is in percent.
    pub balls: Option<(String, u8)>,
    /// Not picked yet: what the avatar may be, the likeliest first, each with the part that says so.
    pub suggest: Vec<(Species, String)>,
    /// The parts with a size slider.
    pub shape: Vec<PartSize>,
    /// Goes up when an avatar was taken off or forgotten.
    pub rev: u32,
}

/// An avatar worn before: as it was then, with what the wearer holds now.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct SeenBody {
    pub id: String,
    pub name: String,
    pub at: i64,
    pub species: Species,
    pub cock: bool,
    pub found: Build,
    pub eggs: bool,
    pub balls: Option<(String, u8)>,
    pub shape: Vec<PartSize>,
    pub tall: Option<f32>,
    /// How much they would come now, in ml.
    pub shot: f64,
    pub arousal: Option<u8>,
    /// In tenths of a week, while pregnant.
    pub week10: Option<u16>,
    /// How often someone finished inside, and how much, while nobody knows yet.
    pub times: u8,
    pub ml: f64,
}

/// What is kept of the avatars.
#[derive(Debug, Default)]
pub(super) struct Keep {
    pub(super) book: Book,
    /// The one worn at the last look.
    worn: Option<String>,
    dirty: bool,
    saved_at: i64,
    rev: u32,
}

/// How often the file is written while an avatar changes, and while it doesn't.
const SAVE_EVERY: i64 = 60_000;
const SAVE_QUIET: i64 = 600_000;

/// What was found on the avatar.
#[derive(Debug, Default)]
pub(super) struct Found {
    hints: Vec<Hint>,
    /// Whether it has a cock, a pussy or both.
    has: Build,
    /// The plugs that are a cock, also those the wearer doesn't have on.
    cocks: Vec<String>,
    /// The other plugs.
    plugs: Vec<String>,
    balls: Option<String>,
    shape: Vec<(Part, String)>,
    /// What the window last heard.
    shown: BodyLive,
}

impl Found {
    /// The size slider of a part, as it is called on the avatar worn.
    pub fn slider(&self, part: Part) -> Option<&str> {
        self.shape.iter().find(|(p, _)| *p == part).map(|(_, n)| n.as_str())
    }
}

impl Engine {
    /// The size slider the wearer picked for this part, as it is called on the avatar worn: `Some(None)` when it isn't
    /// there. Picks from before 0.23, made in the Vore settings, count where the avatar has them.
    pub(super) fn size_pick(&self, part: Part) -> Option<Option<String>> {
        let params = &self.avatar.as_ref()?.params;
        // By its name, or without the number VRCFury puts in front, which changes with uploads.
        let named = |n: &str| params.get(n).or_else(|| params.values().find(|p| plain(&p.name) == plain(n))).map(|p| p.name.clone());
        let own = self.body().and_then(|b| if part == Part::Balls { Some(&b.balls_param) } else { b.sliders.get(&part) }).map_or("", |n| n.trim());
        if !own.is_empty() {
            return Some(named(own));
        }
        let vore = &self.integ.settings.adult.vore;
        VoreKind::ALL.into_iter().filter(|k| Part::of(*k) == part).map(|k| vore.way(k).slider.trim()).filter(|n| !n.is_empty()).find_map(named).map(Some)
    }

    /// The avatar or the settings changed: look at the names on it.
    pub(super) fn refresh_body(&mut self) {
        let wanted = self.bodies_on();
        let body = self.body().cloned().unwrap_or_default();
        let picks = Part::ALL.map(|part| (part, self.size_pick(part)));
        let f = &mut self.found;
        (f.hints, f.has, f.cocks, f.plugs, f.balls, f.shape) = (Vec::new(), Build::Auto, Vec::new(), Vec::new(), None, Vec::new());
        let Some(a) = self.avatar.as_ref().filter(|_| wanted) else { return };
        let params = || a.params.values().map(|p| (p.name.as_str(), p.kind));
        let zones = depth::zones(a.params.keys().map(String::as_str));
        let plugs = zones.iter().filter(|z| z.kind == ZoneKind::Plug).map(|z| z.name.as_str());
        f.hints = species::hints(a.name.as_deref(), plugs, params());
        f.shape = picks.into_iter().filter_map(|(part, pick)| Some((part, pick.unwrap_or_else(|| part.slider(params()))?))).collect();
        // Sorted by name; an avatar can list one plug in two ways.
        f.cocks = zones.iter().filter(|z| z.kind == ZoneKind::Plug && (is_cock(&z.name) || body.cocks.contains_key(&z.name))).map(|z| z.name.clone()).collect();
        f.cocks.dedup();
        f.plugs = zones.iter().filter(|z| z.kind == ZoneKind::Plug && !f.cocks.contains(&z.name)).map(|z| z.name.clone()).collect();
        f.plugs.dedup();
        let cock = f.cocks.iter().any(|n| !body.without(n)) || f.shape.iter().any(|(p, _)| *p == Part::Cock);
        f.has = Build::found(cock, zones.iter().any(|z| z.kind == ZoneKind::Socket && (vaginal(&z.name) || body.pussy.contains(&z.name))));
        if body.balls && self.integ.settings.adult.sps.enabled && body.build.cock(f.has) {
            f.balls = f.shape.iter().find(|(p, _)| *p == Part::Balls).map(|(_, n)| n.clone());
        }
    }

    /// What the wearer said about the avatar they wear, or wore last.
    pub(super) fn body(&self) -> Option<&Body> {
        self.integ.settings.adult.bodies.get(self.last_id())
    }

    /// The avatar worn now, or last.
    fn last_id(&self) -> &str {
        self.avatar.as_ref().map_or(&self.preg.book.worn, |a| &a.id)
    }

    /// The wearer has a cock on the avatar worn now, or last.
    pub(super) fn has_cock(&self) -> bool {
        self.body().map(|b| b.build).unwrap_or_default().cock(self.has())
    }

    /// What the avatar worn now has, or the last one had.
    fn has(&self) -> Build {
        if self.avatar.is_some() { self.found.has } else { self.keep.book.avatars.get(self.last_id()).map_or(Build::Auto, |s| s.found) }
    }

    /// Every cock on it, also those the wearer doesn't have on.
    pub(super) fn all_cocks(&self) -> &[String] {
        if self.avatar.is_some() { &self.found.cocks } else { self.keep.book.avatars.get(self.last_id()).map_or(&[], |s| &s.cocks) }
    }

    /// How tall it is, or was when VRChat told last.
    pub(super) fn last_tall(&self) -> Option<f32> {
        self.tall().or_else(|| self.keep.book.avatars.get(self.last_id())?.tall)
    }

    /// The slider for the balls and where it is, or was when it came off.
    fn last_balls(&self) -> Option<(String, u8)> {
        if self.avatar.is_some() {
            return self.found.balls.clone().map(|n| (n, (self.balls().unwrap_or(0.0) * 100.0).round() as u8));
        }
        self.seen_balls(self.body(), self.keep.book.avatars.get(self.last_id())?)
    }

    fn seen_balls(&self, body: Option<&Body>, seen: &Seen) -> Option<(String, u8)> {
        let has = body.map(|b| b.build).unwrap_or_default().cock(seen.found);
        let counts = has && self.integ.settings.adult.sps.enabled && body.is_none_or(|b| b.balls);
        seen.shape.iter().find(|p| counts && p.part == Part::Balls).map(|p| (p.slider.clone(), p.pct))
    }

    pub(super) fn balls_now(&self) -> Option<f32> {
        if self.avatar.is_some() { self.balls() } else { self.last_balls().map(|b| f32::from(b.1) / 100.0) }
    }

    /// Where the wearer has the slider for the balls, 0 to 1. Not bigger for what is swollen now: that counts elsewhere.
    pub(super) fn balls(&self) -> Option<f32> {
        let v = self.own_size(self.found.balls.as_ref()?)?;
        v.is_finite().then_some(v.clamp(0.0, 1.0))
    }

    /// Where the wearer has a slider, also while a swelling or a kink moves it.
    pub(super) fn own_size(&self, name: &str) -> Option<f32> {
        let a = self.avatar.as_ref()?;
        self.vore.book.was.get(&a.id).and_then(|w| w.get(name).copied()).or_else(|| self.kink_own(name)).or_else(|| Some(a.values.get(name)?.as_f32()))
    }

    pub(super) fn body_view(&self) -> BodyLive {
        let body = self.body();
        let suggest = match (&self.avatar, body.and_then(|b| b.species)) {
            (Some(a), None) => species::suggest(&self.found.hints, |n| a.values.get(n).copied()),
            _ => Vec::new(),
        };
        BodyLive {
            species: body.map(Body::kind).unwrap_or_default(),
            who: self.who(),
            cock: self.has_cock(),
            pussy: body.map(|b| b.build).unwrap_or_default().pussy(self.has()),
            holes: self.odd_holes(body),
            cocks: self.all_cocks().iter().map(|n| CockSeen { name: n.clone(), set: body.and_then(|b| b.cocks.get(n).copied()), on: self.cock_on(n) }).collect(),
            plugs: self.found.plugs.clone(),
            found: self.has(),
            eggs: body.is_some_and(|b| b.lays(self.tune())),
            balls: self.last_balls(),
            suggest,
            shape: self.found.shape.iter().map(|(part, slider)| PartSize { part: *part, slider: slider.clone(), pct: self.slider_pct(slider) }).collect(),
            rev: self.keep.rev,
        }
    }

    fn odd_holes(&self, body: Option<&Body>) -> Vec<(String, bool)> {
        let odd = |z: &&Zone| z.kind == ZoneKind::Socket && !vaginal(&z.name) && !anal(&z.name) && !feet(&z.name);
        self.sps.zones.iter().filter(odd).map(|z| (z.name.clone(), body.is_some_and(|b| b.pussy.contains(&z.name)))).collect()
    }

    pub fn set_seen(&mut self, book: Book) {
        self.keep.book = book;
        self.refresh_cocks();
    }

    /// Remember what the avatar worn looks like. About once a second.
    pub(super) fn body_keep(&mut self, out: &mut Vec<Action>, now: i64) {
        // Nothing is known about it until VRChat described it.
        let worn = self.avatar.as_ref().filter(|a| !a.params.is_empty()).map(|a| a.id.clone());
        let mut save = false;
        if worn != self.keep.worn {
            // The one before is as it was a second ago.
            save = self.keep.worn.is_some();
            self.keep.rev = self.keep.rev.wrapping_add(1);
            self.keep.worn = worn;
        }
        if self.body_look(now) {
            self.keep.dirty = true;
        }
        let k = &mut self.keep;
        let since = now - k.saved_at;
        let due = if k.dirty { !(0..SAVE_EVERY).contains(&since) } else { k.worn.is_some() && self.bodies_on() && !(0..SAVE_QUIET).contains(&since) };
        if save || due {
            self.body_save(out, now);
        }
    }

    fn body_save(&mut self, out: &mut Vec<Action>, now: i64) {
        (self.keep.dirty, self.keep.saved_at) = (false, now);
        out.push(Action::SaveBodies(Box::new(self.keep.book.clone())));
    }

    /// True when something about it is new, apart from the time.
    fn body_look(&mut self, now: i64) -> bool {
        let Some(id) = self.keep.worn.clone().filter(|_| self.bodies_on()) else { return false };
        let Some(a) = &self.avatar else { return false };
        let old = self.keep.book.avatars.get(&id).cloned();
        let was = old.clone().unwrap_or_default();
        let shape = self.found.shape.iter().map(|(part, slider)| {
            // Not told yet: as it was.
            let before = was.shape.iter().find(|s| s.part == *part && s.slider == *slider).filter(|_| !a.values.contains_key(slider));
            PartSize { part: *part, slider: slider.clone(), pct: before.map_or_else(|| (self.own_size(slider).filter(|v| v.is_finite()).unwrap_or(0.0).clamp(0.0, 1.0) * 100.0).round() as u8, |s| s.pct) }
        });
        let adult = &self.integ.settings.adult;
        let live = &self.status.integrations;
        let new = Seen {
            name: a.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or(was.name),
            at: now,
            tall: self.tall().map(|m| (m * 100.0).round() / 100.0).or(was.tall),
            shape: shape.collect(),
            found: self.found.has,
            cocks: self.found.cocks.clone(),
            cocks_on: self.all_at_once().len(),
            // What is off now is as it was.
            arousal: if adult.arousal.enabled { live.arousal.found.then_some(live.arousal.pct) } else { was.arousal },
            week10: if !self.integ.settings.pregnancy_on() {
                was.week10
            } else {
                live.pregnancy.as_ref().filter(|p| p.pregnant && p.source != PregnancySource::Nyamote).map(|p| p.week10.unwrap_or(u16::from(p.progress) * 4))
            },
        };
        let changed = old.is_none_or(|o| Seen { at: now, ..o } != new);
        self.keep.book.avatars.insert(id, new);
        self.keep.book.trim();
        changed
    }

    /// The avatars worn before, the newest first.
    pub fn bodies(&self, now: i64) -> Vec<SeenBody> {
        let adult = &self.integ.settings.adult;
        let mut all: Vec<SeenBody> = self.keep.book.avatars.iter().map(|(id, s)| {
            let body = adult.bodies.get(id);
            let balls = self.seen_balls(body, s);
            let slot = self.slot_of(id);
            // All of theirs together.
            let cocks = s.cocks.iter().filter(|n| body.is_none_or(|b| !b.without(n))).count().min(s.cocks_on).max(1);
            let shot = (0..cocks).map(|i| self.shot_of(body, s.tall, balls.as_ref().map(|b| f32::from(b.1) / 100.0), i, now).ml).sum();
            let (times, ml) = slot.and_then(|s| s.wait.as_ref()).map_or((0, 0.0), |w| (w.times, w.ml));
            SeenBody {
                id: id.clone(),
                name: s.name.clone(),
                at: s.at,
                species: body.map(Body::kind).unwrap_or_default(),
                cock: body.map(|b| b.build).unwrap_or_default().cock(s.found),
                found: s.found,
                eggs: body.is_some_and(|b| b.lays(self.tune())),
                balls,
                shape: s.shape.clone(),
                tall: s.tall,
                shot,
                arousal: s.arousal,
                // Ours goes on by itself; another one is as it was.
                week10: slot.and_then(|s| s.now.as_ref()).map(|p| (p.week(now) * 10.0) as u16).or(s.week10),
                times,
                ml,
            }
        }).collect();
        all.sort_by_key(|s| std::cmp::Reverse(s.at));
        all
    }

    pub fn forget_body(&mut self, id: &str) -> Vec<Action> {
        let mut out = Vec::new();
        if self.keep.book.avatars.remove(id).is_some() {
            self.keep.rev = self.keep.rev.wrapping_add(1);
            self.body_save(&mut out, self.keep.saved_at);
        }
        out
    }

    /// The bridge is closing.
    pub fn bodies_end(&mut self, now: i64) -> Vec<Action> {
        let mut out = Vec::new();
        if self.keep.worn.is_some() && self.bodies_on() {
            self.body_look(now);
            self.body_save(&mut out, now);
        }
        out
    }

    /// Something that fills the Body page is on.
    fn bodies_on(&self) -> bool {
        let s = &self.integ.settings;
        s.adult.sps.enabled || s.pregnancy_on() || s.adult.vore.enabled || s.adult.kink.enabled || s.robot.enabled
    }

    fn who(&self) -> Option<(String, Option<Species>)> {
        let id = self.last_id();
        let (body, seen) = (self.body(), self.keep.book.avatars.get(id));
        let names = [self.avatar.as_ref().and_then(|a| a.name.clone()), body.map(|b| b.name.clone()), seen.map(|s| s.name.clone())];
        let name = names.into_iter().flatten().find(|n| !n.trim().is_empty()).unwrap_or_default();
        (!id.is_empty()).then(|| (name, body.and_then(|b| b.species)))
    }

    fn slider_pct(&self, name: &str) -> u8 {
        let v = self.avatar.as_ref().and_then(|a| a.values.get(name)).map_or(0.0, |v| v.as_f32());
        if v.is_finite() { (v.clamp(0.0, 1.0) * 100.0).round() as u8 } else { 0 }
    }

    /// Whether the window has something new to show.
    pub(super) fn body_changed(&mut self) -> bool {
        let now = self.body_view();
        let new = now != self.found.shown;
        self.found.shown = now;
        new
    }
}

#[cfg(test)]
mod tests {
    use nyamote_protocol::rules::HEIGHT_PARAM;
    use nyamote_protocol::{ParamKind, Value};

    use super::super::tests::{desc_with, ready};
    use super::*;
    use crate::integrations::IntegrationSettings;

    const T0: i64 = 1_790_000_000_000;

    fn saves(out: &[Action]) -> Vec<Book> {
        out.iter().filter_map(|a| if let Action::SaveBodies(b) = a { Some((**b).clone()) } else { None }).collect()
    }

    fn ticks(e: &mut Engine, now: &mut i64, n: usize) -> Vec<Action> {
        (0..n)
            .flat_map(|_| {
                *now += 1000;
                e.sps_tick(*now).0
            })
            .collect()
    }

    #[test]
    fn the_figure_says_whether_they_have_a_cock() {
        let has = |params: &[(&str, ParamKind)], build| {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            s.adult.sps.enabled = true;
            let a = desc_with(params);
            s.adult.bodies.insert(a.id.clone().unwrap(), Body { build, ..Body::default() });
            e.set_integrations(s);
            e.on_avatar(a);
            let mut now = T0;
            ticks(&mut e, &mut now, 2);
            let here = (e.body_view().cock, e.sps_cock(), e.status().integrations.sps.shot > 0.0, e.bodies(now)[0].cock);
            e.on_avatar_unloaded();
            ticks(&mut e, &mut now, 2);
            assert_eq!(e.body_view().cock, here.0, "the same with VRChat closed");
            assert!(here == (true, true, true, true) || here == (false, false, false, false), "{here:?}");
            here.0
        };
        let plug = [("OGB/Pen/P/PenOthers", ParamKind::Float)];
        let slider = [("Body/Cock_Size", ParamKind::Float)];
        let hand = [("OGB/Pen/Finger/PenOthers", ParamKind::Float), ("OGB/Orf/A/PenOthers", ParamKind::Float)];
        assert_eq!([has(&plug, Build::Auto), has(&slider, Build::Plain), has(&hand, Build::Auto)], [true, true, false], "found on the avatar");
        assert_eq!([has(&hand, Build::Male), has(&hand, Build::Both), has(&plug, Build::Female)], [true, true, false], "the pick wins");

        let found = |params: &[(&str, ParamKind)]| {
            let mut e = ready();
            let mut s = IntegrationSettings::default();
            s.adult.kink.enabled = true;
            e.set_integrations(s);
            e.on_avatar(desc_with(params));
            e.body_view().found
        };
        let (cock, pussy, other) = (("OGB/Pen/P/PenOthers", ParamKind::Float), ("OGB/Orf/Pussy/PenOthers", ParamKind::Float), ("OGB/Orf/Mouth/PenOthers", ParamKind::Float));
        assert_eq!([found(&[cock, pussy]), found(&[cock, other]), found(&[pussy, hand[0]]), found(&[other])], [Build::Both, Build::Male, Build::Female, Build::Auto]);
    }

    #[test]
    fn an_avatar_stays_as_it_was_last_worn() {
        let (mut e, mut now) = (ready(), T0);
        let mut s = IntegrationSettings::default();
        s.adult.sps.enabled = true;
        let mut fox = desc_with(&[("Body/Balls_Size", ParamKind::Float), ("Body/Belly_Size", ParamKind::Float), (HEIGHT_PARAM, ParamKind::Float)]);
        let id = fox.id.clone().unwrap();
        s.adult.bodies.insert(id.clone(), Body { species: Some(Species::Equine), build: Build::Both, ..Body::default() });
        e.set_integrations(s.clone());
        e.on_avatar(fox.clone());
        for (n, v) in [("Body/Balls_Size", 0.5), ("Body/Belly_Size", 0.3), (HEIGHT_PARAM, 2.0)] {
            e.on_param(n, Value::Float(v));
        }
        assert_eq!(saves(&ticks(&mut e, &mut now, 5)).len(), 1);
        let shot = e.status().integrations.sps.shot;
        // At most once a minute, however much it moves.
        let out: Vec<_> = (0..50).flat_map(|n| {
            e.on_param("Body/Belly_Size", Value::Float(n as f32 / 100.0));
            ticks(&mut e, &mut now, 1)
        }).collect();
        assert!(saves(&out).is_empty());
        let rev = e.body_view().rev;

        // Another one on, then VRChat closed: both are there, the newest first.
        let mut wolf = desc_with(&[("Body/Butt_Size", ParamKind::Float)]);
        (wolf.id, wolf.name) = (Some("avtr_wolf".into()), Some("Wolf".into()));
        e.on_avatar_change("avtr_wolf".into());
        e.on_avatar(wolf);
        let saved = saves(&ticks(&mut e, &mut now, 3));
        assert_eq!(saved[0].avatars[&id].shape.iter().find(|p| p.part == Part::Belly).unwrap().pct, 49);
        assert_ne!(e.body_view().rev, rev);
        e.on_avatar_unloaded();
        assert_eq!(saves(&ticks(&mut e, &mut now, 3)).len(), 1);
        assert!(saves(&ticks(&mut e, &mut now, 1300)).is_empty(), "nothing is worn");
        // The row about the species names the one worn last.
        assert_eq!(e.body_view().who, Some(("Wolf".into(), None)));
        let all = e.bodies(now);
        assert_eq!(all.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["avtr_wolf", id.as_str()]);
        let was = &all[1];
        assert_eq!((was.species, was.tall, was.balls.as_ref().unwrap().1, was.shot.round()), (Species::Equine, Some(2.0), 50, shot.round()));
        assert_eq!((all[0].tall, all[0].name.as_str()), (None, "Wolf"));

        // Put on again: what VRChat didn't tell yet is as it was.
        fox.params.iter_mut().for_each(|p| p.value = None);
        let fox_again = fox.clone();
        e.on_avatar(fox);
        ticks(&mut e, &mut now, 2);
        e.on_avatar_unloaded();
        assert_eq!(e.body_view().who.unwrap().1, Some(Species::Equine));
        // VRChat closed: how much is still told from its height and balls, not from a usual body.
        ticks(&mut e, &mut now, 2);
        let live = e.status().integrations;
        assert_eq!((live.sps.shot.round(), live.sps.tall, live.body.balls.unwrap().1), (shot.round(), Some(2.0), 50));
        e.on_avatar(fox_again);
        ticks(&mut e, &mut now, 2);
        assert_eq!(e.bodies(now)[0].shape.iter().find(|p| p.part == Part::Balls).unwrap().pct, 50);
        assert_eq!(saves(&e.bodies_end(now)).len(), 1);

        // Forgotten, and nothing new is kept with all of it off.
        assert_eq!(saves(&e.forget_body("avtr_wolf")).len(), 1);
        assert!(e.forget_body("avtr_wolf").is_empty());
        e.set_integrations(IntegrationSettings::default());
        e.forget_body(&id);
        assert!(saves(&ticks(&mut e, &mut now, 1300)).is_empty() && e.bodies(now).is_empty() && e.bodies_end(now).is_empty());
    }

    #[test]
    fn a_plug_with_another_name_can_be_their_cock() {
        let params = [("OGB/Pen/HandyHorse/PenOthers", ParamKind::Float), ("OGB/Pen/Tongue/PenOthers", ParamKind::Float)];
        let mut e = ready();
        let mut s = IntegrationSettings::default();
        s.adult.sps.enabled = true;
        e.set_integrations(s.clone());
        e.on_avatar(desc_with(&params));
        let v = e.body_view();
        assert!(!v.cock && v.cocks.is_empty());
        assert_eq!(v.plugs, ["HandyHorse", "Tongue"]);
        s.adult.bodies.insert(super::super::tests::AV.into(), Body { cocks: [("HandyHorse".to_owned(), Wear::On)].into(), ..Body::default() });
        e.set_integrations(s);
        let v = e.body_view();
        assert!(v.cock && v.cocks.len() == 1 && e.my_cocks() == ["HandyHorse"]);
        assert_eq!(v.plugs, ["Tongue"]);
    }
}
