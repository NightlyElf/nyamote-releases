//! The Kinks integration on the wire: swelling, milk, heat, pet commands, timed bonds, tally marks and the collar.
//! Viewers name things by id. Parameters, phrases and what a reward does stay on the wearer's PC.

use serde::{Deserialize, Serialize};

pub const MAX_PET_COMMANDS: usize = 12;
pub const MAX_BONDS: usize = 8;
/// The longest a viewer can lock something on, in minutes.
pub const MAX_BOND_MIN: u16 = 240;
/// The longest worship, in minutes.
pub const MAX_WORSHIP_MIN: u8 = 30;
/// The longest name of a command or a bond, in characters.
pub const MAX_KINK_NAME: usize = 24;

fn no(b: &bool) -> bool {
    !*b
}

/// Who may use a part.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KinkWho {
    /// They only see it.
    Nobody,
    /// Only who holds the wearer's collar.
    Collar,
    #[default]
    Everyone,
}

impl KinkWho {
    pub fn lets(self, collar: bool) -> bool {
        match self {
            Self::Nobody => false,
            Self::Collar => collar,
            Self::Everyone => true,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SwellPart {
    Belly,
    Breasts,
    Balls,
}

impl SwellPart {
    pub const ALL: [SwellPart; 3] = [SwellPart::Belly, SwellPart::Breasts, SwellPart::Balls];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HeatKind {
    Heat,
    Rut,
}

/// What the wearer shows. A part that is off is left out.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct KinkStatus {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub swell: Option<Swell>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub milk: Option<Milk>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heat: Option<HeatKind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pet: Option<Pet>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bonds: Option<Bonds>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uses: Option<Uses>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collar: Option<Collar>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ask: Option<Ask>,
    /// Aftercare: nothing can start until then, in unix seconds.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub care: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worship: Option<Worship>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub feet: Option<Feet>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub soles: Option<Soles>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trance: Option<Trance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slime: Option<Slime>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bladder: Option<Bladder>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skin: Option<Skin>,
}

/// Hypnosis.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Trance {
    /// Who may start and end one.
    pub who: KinkWho,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<TranceNow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranceNow {
    /// They wake up by themselves then, in unix seconds.
    pub until: i64,
    /// How deep.
    pub pct: u8,
}

/// Tentacles or slime.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Slime {
    pub who: KinkWho,
    /// How far up it is.
    pub pct: u8,
    /// A viewer holds them there.
    #[serde(default, skip_serializing_if = "no")]
    pub held: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bladder {
    pub who: KinkWho,
    pub pct: u8,
    /// They were told to hold it.
    #[serde(default, skip_serializing_if = "no")]
    pub hold: bool,
    /// Right now they can't.
    #[serde(default, skip_serializing_if = "no")]
    pub goes: bool,
}

/// What others left on the wearer. Each only when they show it.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Skin {
    /// Spanks today.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spanks: Option<u32>,
    /// Hickeys, bites and lipstick.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub marks: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scent: Option<Scent>,
    /// Cum drunk, in percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drunk: Option<u8>,
    /// They show themselves.
    #[serde(skip_serializing_if = "no")]
    pub exposed: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scent {
    /// How often they were marked; from [`CLAIMED`] on they are claimed.
    pub times: u8,
    /// A linked partner, when the wearer shows names.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub by: String,
}

pub const CLAIMED: u8 = 3;

/// The holder of the collar can tell the wearer to worship someone's feet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worship {
    pub max_min: u8,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<WorshipNow>,
    /// How much of the last one they did, in percent, until the holder decided.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub done: Option<u8>,
    /// The holder can say how. Older bridges can't.
    #[serde(default, skip_serializing_if = "no")]
    pub orders: bool,
}

/// How the wearer has to do it. Only that way counts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorshipWith {
    #[default]
    Any,
    Hands,
    Mouth,
    /// At the same time.
    Both,
}

impl WorshipWith {
    pub fn right(self, hands: bool, mouth: bool) -> bool {
        match self {
            Self::Any => hands || mouth,
            Self::Hands => hands,
            Self::Mouth => mouth,
            Self::Both => hands && mouth,
        }
    }

    fn any(&self) -> bool {
        *self == Self::Any
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorshipNow {
    /// Over by then, in unix seconds.
    pub until: i64,
    /// How much of the whole time they did so far.
    pub pct: u8,
    #[serde(default, skip_serializing_if = "WorshipWith::any")]
    pub with: WorshipWith,
    /// They do it that way right now.
    #[serde(default, skip_serializing_if = "no")]
    pub right: bool,
}

/// Feet of others on the wearer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Feet {
    pub stomped: u32,
    /// Someone stands on them now.
    #[serde(default, skip_serializing_if = "no")]
    pub trapped: bool,
}

/// Viewers can touch the wearer's feet on a picture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Soles {
    pub who: KinkWho,
    /// How ticklish they are now, in percent. `None`: they aren't.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ticklish: Option<u8>,
    #[serde(default, skip_serializing_if = "no")]
    pub laughs: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FootTouch {
    Rub,
    Tickle,
    Kiss,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Swell {
    pub who: KinkWho,
    pub parts: Vec<SwellNow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SwellNow {
    pub part: SwellPart,
    /// Of the wearer's own maximum.
    pub pct: u8,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Milk {
    pub who: KinkWho,
    /// How full they are.
    pub pct: u8,
    /// Milked so far, in ml.
    pub ml: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pet {
    pub who: KinkWho,
    /// What the pet is called; may be empty.
    #[serde(default)]
    pub name: String,
    pub commands: Vec<KinkItem>,
    pub treats: u32,
    /// The command they follow now.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub doing: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KinkItem {
    pub id: u32,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bonds {
    pub who: KinkWho,
    pub list: Vec<Bond>,
    /// Locking something on adds the same time to the wearer's real lock.
    #[serde(default, skip_serializing_if = "no")]
    pub real: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Bond {
    pub id: u32,
    pub name: String,
    pub max_min: u16,
    /// Locked on until then, in unix seconds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub until: Option<i64>,
    /// The wearer just got out of it, so it can't be locked on for a while.
    #[serde(default, skip_serializing_if = "no")]
    pub out: bool,
    /// They have it on by themselves, or someone in game put it on. Nothing holds it there.
    #[serde(default, skip_serializing_if = "no")]
    pub worn: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Uses {
    /// Since the marks were washed off.
    pub marks: u32,
    pub total: u32,
}

/// The holder's buttons. What each does is the wearer's secret.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Collar {
    pub reward: bool,
    pub punish: bool,
}

/// The wearer asks before they finish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ask {
    /// Who may answer.
    pub who: KinkWho,
    /// `None`: they haven't asked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub now: Option<AskNow>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskNow {
    /// The answer, or `None` while they wait for one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub said: Option<Answer>,
    /// Over by then, in unix seconds.
    pub until: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    Yes,
    /// The toys get weaker for a while.
    NotYet,
    /// The toys stop for a while.
    Denied,
}

/// One thing a viewer does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum KinkAct {
    Inflate { part: SwellPart },
    Milk,
    Command { id: u32 },
    Treat,
    /// Lock it on, or change how long it still is.
    Bond { id: u32, mins: u16 },
    Free { id: u32 },
    /// Only for who holds the collar.
    Reward,
    Punish,
    /// Only while the wearer asks, or to change the answer.
    Answer { say: Answer },
    /// Only for who holds the collar, both.
    Worship {
        mins: u8,
        #[serde(default, skip_serializing_if = "WorshipWith::any")]
        with: WorshipWith,
    },
    /// Another way, while it goes on.
    Order { with: WorshipWith },
    EndWorship,
    /// A finger on a sole, ten times a second at most. It fades by itself.
    Foot { how: FootTouch },
    Trance,
    Wake,
    /// Hold them in it, or let go.
    Slime { on: bool },
    /// "Hold it", or let them go.
    Bladder { hold: bool },
    /// Only from the server: the holder left, so what they started on a toy ends.
    Left,
}

impl KinkStatus {
    /// Whether someone could do this at all, whatever goes on right now. Only for what stays until they leave.
    pub fn lets(&self, act: KinkAct, collar: bool) -> bool {
        match act {
            KinkAct::Trance | KinkAct::Wake => self.trance.map(|t| t.who),
            KinkAct::Slime { .. } => self.slime.map(|s| s.who),
            KinkAct::Bladder { .. } => self.bladder.map(|b| b.who),
            _ => None,
        }
        .is_some_and(|w| w.lets(collar))
    }

    /// The parts, for a panel or a server that wants to know if there is anything.
    pub fn any(&self) -> bool {
        *self != Self::default()
    }

    /// Whether this is open for a viewer now, with or without the collar.
    pub fn allows(&self, act: KinkAct, collar: bool) -> bool {
        match act {
            KinkAct::Inflate { part } => self.swell.as_ref().is_some_and(|s| s.who.lets(collar) && s.parts.iter().any(|p| p.part == part)),
            KinkAct::Milk => self.milk.as_ref().is_some_and(|m| m.who.lets(collar)),
            KinkAct::Command { id } => self.pet.as_ref().is_some_and(|p| p.who.lets(collar) && p.commands.iter().any(|c| c.id == id)),
            KinkAct::Treat => self.pet.as_ref().is_some_and(|p| p.who.lets(collar)),
            KinkAct::Bond { id, .. } => self.bonds.as_ref().is_some_and(|b| b.who.lets(collar) && b.list.iter().any(|b| b.id == id && !b.out)),
            KinkAct::Free { id } => self.bonds.as_ref().is_some_and(|b| b.who.lets(collar) && b.list.iter().any(|b| b.id == id && b.until.is_some())),
            KinkAct::Reward => collar && self.collar.is_some_and(|c| c.reward),
            KinkAct::Punish => collar && self.collar.is_some_and(|c| c.punish),
            KinkAct::Answer { .. } => self.ask.is_some_and(|a| a.who.lets(collar) && a.now.is_some()),
            KinkAct::Worship { .. } => collar && self.worship.is_some_and(|w| w.now.is_none()),
            KinkAct::EndWorship => collar && self.worship.is_some_and(|w| w.now.is_some()),
            KinkAct::Order { .. } => collar && self.worship.is_some_and(|w| w.orders && w.now.is_some()),
            KinkAct::Foot { .. } => self.care.is_none() && self.soles.is_some_and(|s| s.who.lets(collar)),
            KinkAct::Trance => self.trance.is_some_and(|t| t.who.lets(collar) && t.now.is_none()),
            KinkAct::Wake => self.trance.is_some_and(|t| t.who.lets(collar) && t.now.is_some()),
            KinkAct::Slime { on } => self.slime.is_some_and(|s| s.who.lets(collar) && s.held != on),
            KinkAct::Bladder { hold } => self.bladder.is_some_and(|b| b.who.lets(collar) && if hold { !b.hold && !b.goes } else { !b.goes && (b.hold || b.pct > 0) }),
            KinkAct::Left => false,
        }
    }

    /// Cut to what a panel takes, whatever a bridge sends.
    pub fn tidy(mut self) -> Self {
        // Browsers read numbers as doubles.
        const MOST: u64 = 1 << 53;
        let name = |s: &mut String| *s = s.chars().filter(|c| !c.is_control()).take(MAX_KINK_NAME).collect();
        if let Some(s) = &mut self.swell {
            s.parts.sort_by_key(|p| p.part);
            s.parts.dedup_by_key(|p| p.part);
            s.parts.iter_mut().for_each(|p| p.pct = p.pct.min(100));
        }
        if let Some(m) = &mut self.milk {
            (m.pct, m.ml) = (m.pct.min(100), m.ml.min(MOST));
        }
        if let Some(p) = &mut self.pet {
            name(&mut p.name);
            p.commands.truncate(MAX_PET_COMMANDS);
            p.commands.iter_mut().for_each(|c| name(&mut c.name));
        }
        if let Some(w) = &mut self.worship {
            w.max_min = w.max_min.clamp(1, MAX_WORSHIP_MIN);
            w.done = w.done.map(|d| d.min(100));
            w.now = w.now.map(|n| WorshipNow { pct: n.pct.min(100), ..n });
        }
        if let Some(s) = &mut self.soles {
            s.ticklish = s.ticklish.map(|t| t.min(100));
        }
        self.trance = self.trance.map(|t| Trance { now: t.now.map(|n| TranceNow { pct: n.pct.min(100), ..n }), ..t });
        self.slime = self.slime.map(|s| Slime { pct: s.pct.min(100), ..s });
        self.bladder = self.bladder.map(|b| Bladder { pct: b.pct.min(100), ..b });
        if let Some(s) = &mut self.skin {
            s.drunk = s.drunk.map(|d| d.min(100));
            if let Some(s) = &mut s.scent {
                name(&mut s.by);
            }
        }
        if let Some(b) = &mut self.bonds {
            b.list.truncate(MAX_BONDS);
            for b in &mut b.list {
                name(&mut b.name);
                b.max_min = b.max_min.clamp(1, MAX_BOND_MIN);
            }
        }
        self
    }
}

/// What the holder of the collar and the wearer see on a panel, beside [`KinkStatus`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KinkView {
    #[serde(flatten)]
    pub now: KinkStatus,
    /// This viewer holds the collar.
    #[serde(default, skip_serializing_if = "no")]
    pub holder: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status() -> KinkStatus {
        KinkStatus {
            swell: Some(Swell { who: KinkWho::Everyone, parts: vec![SwellNow { part: SwellPart::Belly, pct: 250 }] }),
            bonds: Some(Bonds { who: KinkWho::Collar, list: vec![Bond { id: 4, name: "Cuffs\u{7}".repeat(20), max_min: 9999, until: None, out: false, worn: false }], real: false }),
            collar: Some(Collar { reward: true, punish: false }),
            ..Default::default()
        }
    }

    #[test]
    fn only_what_is_open_and_for_whom() {
        let s = status();
        assert!(s.allows(KinkAct::Inflate { part: SwellPart::Belly }, false));
        assert!(!s.allows(KinkAct::Inflate { part: SwellPart::Balls }, true), "that part is off");
        assert!(!s.allows(KinkAct::Milk, true), "off");
        assert!(!s.allows(KinkAct::Bond { id: 4, mins: 5 }, false) && s.allows(KinkAct::Bond { id: 4, mins: 5 }, true));
        assert!(!s.allows(KinkAct::Free { id: 5 }, true) && !s.allows(KinkAct::Free { id: 4 }, true), "it isn't on");
        let mut t = s.clone();
        t.bonds.as_mut().unwrap().list[0].out = true;
        assert!(!t.allows(KinkAct::Bond { id: 4, mins: 5 }, true), "they just got out");
        assert!(!s.allows(KinkAct::Reward, false) && s.allows(KinkAct::Reward, true) && !s.allows(KinkAct::Punish, true));
        assert!(!s.allows(KinkAct::Left, true), "only the server says that");
        assert!(!KinkWho::Nobody.lets(true));
        let yes = KinkAct::Answer { say: Answer::Yes };
        assert!(!s.allows(yes, true), "off");
        let asks = |who, now| KinkStatus { ask: Some(Ask { who, now }), ..Default::default() };
        let now = Some(AskNow { said: None, until: 1 });
        assert!(!asks(KinkWho::Collar, None).allows(yes, true), "nobody asked");
        assert!(asks(KinkWho::Collar, now).allows(yes, true) && !asks(KinkWho::Collar, now).allows(yes, false));
        let w = |now| KinkStatus { worship: Some(Worship { max_min: 200, now, done: Some(200), orders: true }), ..Default::default() };
        let (start, end, on) = (KinkAct::Worship { mins: 5, with: WorshipWith::Any }, KinkAct::EndWorship, w(Some(WorshipNow { until: 1, pct: 200, with: WorshipWith::Both, right: true })));
        assert!(w(None).allows(start, true) && !w(None).allows(start, false) && !w(None).allows(end, true) && !s.allows(start, true));
        assert!(on.allows(end, true) && !on.allows(end, false) && !on.allows(start, true), "one at a time");
        let order = KinkAct::Order { with: WorshipWith::Mouth };
        assert!(on.allows(order, true) && !on.allows(order, false) && !w(None).allows(order, true));
        let mut old = on.clone();
        old.worship.as_mut().unwrap().orders = false;
        assert!(!old.allows(order, true), "an older bridge");
        assert_eq!(on.tidy().worship, Some(Worship { max_min: MAX_WORSHIP_MIN, now: Some(WorshipNow { until: 1, pct: 100, with: WorshipWith::Both, right: true }), done: Some(100), orders: true }));
        let feet = |who| KinkStatus { soles: Some(Soles { who, ticklish: Some(200), laughs: false }), ..Default::default() };
        let rub = KinkAct::Foot { how: FootTouch::Rub };
        assert!(feet(KinkWho::Everyone).allows(rub, false) && !feet(KinkWho::Collar).allows(rub, false) && feet(KinkWho::Collar).allows(rub, true));
        assert!(!feet(KinkWho::Nobody).allows(rub, true) && !s.allows(rub, true) && !KinkStatus { care: Some(1), ..feet(KinkWho::Everyone) }.allows(rub, true));
        assert_eq!(feet(KinkWho::Everyone).tidy().soles.unwrap().ticklish, Some(100));
    }

    #[test]
    fn trance_slime_and_bladder() {
        let (yes, holder) = (KinkWho::Everyone, KinkWho::Collar);
        let s = |who, on: bool| KinkStatus {
            trance: Some(Trance { who, now: on.then_some(TranceNow { until: 1, pct: 200 }) }),
            slime: Some(Slime { who, pct: 200, held: on }),
            bladder: Some(Bladder { who, pct: 200, hold: on, goes: false }),
            skin: Some(Skin { drunk: Some(200), scent: Some(Scent { times: 9, by: "Fox\u{7}".repeat(20) }), ..Skin::default() }),
            ..KinkStatus::default()
        };
        let (start, stop) = ([KinkAct::Trance, KinkAct::Slime { on: true }, KinkAct::Bladder { hold: true }], [KinkAct::Wake, KinkAct::Slime { on: false }, KinkAct::Bladder { hold: false }]);
        for (on, off) in start.into_iter().zip(stop) {
            assert!(s(yes, false).allows(on, false) && !s(yes, true).allows(on, true), "{on:?} once");
            assert!(!s(holder, false).allows(on, false) && s(holder, false).allows(on, true), "{on:?} is the holder's");
            assert!(s(yes, true).allows(off, false) && !s(holder, true).allows(off, false) && s(holder, true).allows(off, true), "{off:?}");
            assert!(!s(KinkWho::Nobody, false).allows(on, true) && !KinkStatus::default().allows(on, true) && !KinkStatus::default().allows(off, true));
        }
        let t = s(yes, true).tidy();
        assert_eq!((t.trance.unwrap().now.unwrap().pct, t.slime.unwrap().pct, t.bladder.unwrap().pct), (100, 100, 100));
        let skin = t.skin.unwrap();
        assert_eq!((skin.drunk, skin.scent.unwrap().by.chars().count()), (Some(100), MAX_KINK_NAME));
        assert_eq!(serde_json::to_string(&KinkAct::Bladder { hold: true }).unwrap(), r#"{"do":"bladder","hold":true}"#);
        assert_eq!(serde_json::to_string(&KinkStatus { skin: Some(Skin { spanks: Some(3), ..Skin::default() }), ..KinkStatus::default() }).unwrap(), r#"{"skin":{"spanks":3}}"#);
    }

    #[test]
    fn tidied_and_on_the_wire() {
        let s = status().tidy();
        assert_eq!(s.swell.as_ref().unwrap().parts[0].pct, 100);
        let b = &s.bonds.as_ref().unwrap().list[0];
        assert_eq!((b.name.chars().count(), b.max_min, b.name.contains('\u{7}')), (MAX_KINK_NAME, MAX_BOND_MIN, false));
        let v = KinkView { now: s, holder: true };
        let json = serde_json::to_string(&v).unwrap();
        assert!(json.contains(r#""holder":true"#) && !json.contains("milk"), "{json}");
        assert_eq!(serde_json::from_str::<KinkView>(&json).unwrap(), v);
        assert_eq!(serde_json::to_string(&KinkAct::Inflate { part: SwellPart::Belly }).unwrap(), r#"{"do":"inflate","part":"belly"}"#);
        assert_eq!(serde_json::to_string(&KinkAct::Answer { say: Answer::NotYet }).unwrap(), r#"{"do":"answer","say":"not_yet"}"#);
        // What an older bridge or panel says, and what it gets.
        let plain = KinkAct::Worship { mins: 5, with: WorshipWith::Any };
        assert_eq!(serde_json::to_string(&plain).unwrap(), r#"{"do":"worship","mins":5}"#);
        assert_eq!(serde_json::from_str::<KinkAct>(r#"{"do":"worship","mins":5}"#).unwrap(), plain);
        assert_eq!(serde_json::to_string(&KinkAct::Foot { how: FootTouch::Tickle }).unwrap(), r#"{"do":"foot","how":"tickle"}"#);
        // Walking the wearer from the panel was removed: an older bridge still offers it, and nobody can ask for it.
        assert_eq!(serde_json::from_str::<Collar>(r#"{"reward":true,"punish":false,"leash":true}"#).unwrap(), Collar { reward: true, punish: false });
        assert!(serde_json::from_str::<KinkAct>(r#"{"do":"tug","way":"back"}"#).is_err());
        assert_eq!(serde_json::from_str::<KinkStatus>("{}").unwrap(), KinkStatus::default());
    }
}
