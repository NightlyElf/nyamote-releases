//! What the wearer is on the avatar they wear: their pick, or what the names on the avatar suggest.

use serde::Serialize;

use super::Engine;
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

impl Engine {
    /// The avatar or the settings changed: look at the names on it.
    pub(super) fn refresh_body(&mut self) {
        let (cock, wanted) = (self.sps_cock(), self.sps_cock() || self.integ.settings.pregnancy_on() || self.integ.settings.adult.vore.enabled);
        let body = self.body().cloned().unwrap_or_default();
        let f = &mut self.found;
        (f.hints, f.balls, f.shape) = (Vec::new(), None, Vec::new());
        let Some(a) = self.avatar.as_ref().filter(|_| wanted) else { return };
        let params = || a.params.values().map(|p| (p.name.as_str(), p.kind));
        let zones = depth::zones(a.params.keys().map(String::as_str));
        let plugs = zones.iter().filter(|z| z.kind == ZoneKind::Plug).map(|z| z.name.as_str());
        f.hints = species::hints(a.name.as_deref(), plugs, params());
        f.balls = match body.balls_param.trim() {
            _ if !body.balls || !cock => None,
            "" => species::balls_slider(params()),
            own => a.params.contains_key(own).then(|| own.to_owned()),
        };
        f.shape = Part::ALL
            .into_iter()
            .filter_map(|part| {
                let own = if part == Part::Balls { Some(&body.balls_param) } else { body.sliders.get(&part) };
                let name = match own.map(|n| n.trim()).unwrap_or_default() {
                    "" => part.slider(params()),
                    own => a.params.contains_key(own).then(|| own.to_owned()),
                };
                Some((part, name?))
            })
            .collect();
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
