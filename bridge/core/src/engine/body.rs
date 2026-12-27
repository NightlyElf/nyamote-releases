//! What the wearer is on the avatar they wear: their pick, or what the names on the avatar suggest.

use serde::Serialize;

use nyamote_protocol::bridge::VoreKind;

use super::{plain, Engine};
use crate::depth::{self, ZoneKind};
use crate::shape::{Part, PartSize};
use crate::species::{self, Body, Hint, Species};

/// What the window shows.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct BodyLive {
    pub species: Species,
    /// They leave eggs in others.
    pub eggs: bool,
    /// The slider for the size of the balls, and where it is in percent.
    pub balls: Option<(String, u8)>,
    /// Not picked yet: what the avatar may be, the likeliest first, each with the part that says so.
    pub suggest: Vec<(Species, String)>,
    /// The parts with a size slider.
    pub shape: Vec<PartSize>,
}

/// What was found on the avatar.
#[derive(Debug, Default)]
pub(super) struct Found {
    hints: Vec<Hint>,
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
        let (cock, wanted) = (self.sps_cock(), self.integ.settings.adult.sps.enabled || self.integ.settings.pregnancy_on() || self.integ.settings.adult.vore.enabled || self.integ.settings.adult.kink.enabled || self.integ.settings.robot.enabled);
        let body = self.body().cloned().unwrap_or_default();
        let picks = Part::ALL.map(|part| (part, self.size_pick(part)));
        let f = &mut self.found;
        (f.hints, f.balls, f.shape) = (Vec::new(), None, Vec::new());
        let Some(a) = self.avatar.as_ref().filter(|_| wanted) else { return };
        let params = || a.params.values().map(|p| (p.name.as_str(), p.kind));
        let zones = depth::zones(a.params.keys().map(String::as_str));
        let plugs = zones.iter().filter(|z| z.kind == ZoneKind::Plug).map(|z| z.name.as_str());
        f.hints = species::hints(a.name.as_deref(), plugs, params());
        f.shape = picks.into_iter().filter_map(|(part, pick)| Some((part, pick.unwrap_or_else(|| part.slider(params()))?))).collect();
        if body.balls && cock {
            f.balls = f.shape.iter().find(|(p, _)| *p == Part::Balls).map(|(_, n)| n.clone());
        }
    }

    /// What the wearer said about the avatar they wear, or wore last.
    pub(super) fn body(&self) -> Option<&Body> {
        let id = self.avatar.as_ref().map_or(&self.preg.book.worn, |a| &a.id);
        self.integ.settings.adult.bodies.get(id)
    }

    /// Where the slider for the balls is, 0 to 1.
    pub(super) fn balls(&self) -> Option<f32> {
        let v = self.avatar.as_ref()?.values.get(self.found.balls.as_ref()?)?.as_f32();
        v.is_finite().then_some(v.clamp(0.0, 1.0))
    }

    pub(super) fn body_view(&self) -> BodyLive {
        let body = self.body();
        let suggest = match (&self.avatar, body.and_then(|b| b.species)) {
            (Some(a), None) => species::suggest(&self.found.hints, |n| a.values.get(n).copied()),
            _ => Vec::new(),
        };
        BodyLive {
            species: body.map(Body::kind).unwrap_or_default(),
            eggs: body.is_some_and(Body::lays),
            balls: self.found.balls.clone().map(|n| (n, (self.balls().unwrap_or(0.0) * 100.0).round() as u8)),
            suggest,
            shape: self.found.shape.iter().map(|(part, slider)| PartSize { part: *part, slider: slider.clone(), pct: self.slider_pct(slider) }).collect(),
        }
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
