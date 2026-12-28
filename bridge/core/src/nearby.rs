//! Avatars that are close together tell each other something, such as "you got eaten": eight contacts on one
//! that go on and off, felt by eight on the other. No server and no VRChat API, only the avatars. Anyone can
//! build an avatar that says anything, so nothing here may start a shocker or a toy, or touch a lock. A toy pattern
//! is only a number that the server has to accept (see `engine/pattern.rs`).
//!
//! A message is 30 bits: one that flips, the kind (5), a number (16) and a check (8). It goes in five steps of
//! six bits. The two other contacts say which step it is, so that two equal steps are told apart.

use std::collections::VecDeque;

use nyamote_protocol::bridge::{LinkWho, VoreKind};
use serde::{Deserialize, Serialize};

/// The avatar's own contacts, synced so that others see them.
pub const OUT: &str = "Nyamote/Near/Out";
/// What they feel of someone else's.
pub const IN: &str = "Nyamote/Near/In";
/// The same from further away (3 m instead of 1.5 m), only for [`Signal::Together`]. Since our package 2.4.0.
pub const WIDE: &str = "Nyamote/Near/Wide";
/// The crystal above the head: at least one partner is linked. Synced, so everyone sees it.
pub const LINKED: &str = "Nyamote/Near/Linked";
/// The wearer's head or feet are at someone's mouth.
pub const AT_MOUTH: &str = "Nyamote/Near/Mouth";
/// The wearer lets others eat them, from their menu.
pub const OPEN: &str = "Nyamote/Vore/Open";
pub const BELLY: &str = "Nyamote/Touch/Belly";
pub const HUG: &str = "Nyamote/Touch/Hug";
/// The wearer's own hand on someone else's head. Since our package 2.5.0.
pub const REACH: &str = "Nyamote/Touch/Reach";
/// Buttons in the avatar's menu: share the panel, partner up, and yes to the one question that waits.
pub const SHARE: &str = "Nyamote/Near/Share";
pub const PARTNER: &str = "Nyamote/Near/Partner";
pub const YES: &str = "Nyamote/Near/Yes";
/// A number from the menu: which saved toy pattern to play for whoever is close, or stop.
pub const PATTERN: &str = "Nyamote/Near/Pattern";
/// A number from the menu: something from [`COMMANDS`], or milking and a treat before them.
pub const DO: &str = "Nyamote/Near/Do";
pub const COMMANDS: [&str; 6] = ["Sit", "Kneel", "Beg", "Roll over", "Speak", "Come here"];
/// The switch in the menu: share and accept by itself.
pub const AUTO: &str = "Nyamote/Near/Auto";

/// VRChat sends parameters a few times a second at best.
const STEP_MS: i64 = 400;
/// The contacts don't all change in the same frame.
const STEADY_MS: i64 = 100;
/// The next step has to come within this.
const LOST_MS: i64 = 2_000;
/// The same message again within this is the second time it is sent.
const AGAIN_MS: i64 = 15_000;
const STEPS: usize = 5;
const TIMES: usize = 2;
const MAX_WAITING: usize = 12;

/// What the wearer tells and hears. All off until they turn it on; `carry` goes along with `finish`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NearbySettings {
    pub enabled: bool,
    pub vore: bool,
    /// Whoever ate the wearer may digest them.
    pub digest: bool,
    /// Finishing inside someone, how much, and what the wearer is.
    pub finish: bool,
    /// A pregnancy that comes of it shows the same for both, through the server while it lasts, and with whom.
    pub carry: bool,
    pub carry_who: LinkWho,
    /// A code of the wearer's VRChat name goes along.
    pub name: bool,
    /// A hand on the belly gets a little kick back.
    pub belly: bool,
    /// Hugs are felt on the haptic vest.
    pub hug: bool,
    /// Milk, treat and command each other. Nothing of it moves a device.
    pub kinks: bool,
    /// Share the panel and partner up in game.
    pub meet: bool,
    /// With linked partners, through the server: heat spreads, finishing together, whose milk goes where, and whose
    /// headpats these are.
    pub heat: bool,
    pub both: bool,
    pub drink: bool,
    pub pats: bool,
    /// A partner who isn't heard for a while isn't linked any more.
    pub far: bool,
    /// What "Auto share" in the avatar's menu does by itself while it is on, and for whom.
    #[serde(default = "yes")]
    pub auto_panel: bool,
    pub auto_partner: bool,
    pub auto_who: LinkWho,
    /// Send toy patterns, and feel those of people the wearer allowed on the website.
    pub patterns: bool,
    /// One runs this many minutes at most.
    pub pattern_min: u8,
}

fn yes() -> bool {
    true
}

impl Default for NearbySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            vore: false,
            digest: false,
            finish: false,
            carry: true,
            carry_who: LinkWho::Friends,
            name: false,
            belly: false,
            hug: false,
            kinks: false,
            meet: false,
            heat: false,
            both: false,
            drink: false,
            pats: false,
            far: false,
            auto_panel: true,
            auto_partner: false,
            auto_who: LinkWho::Friends,
            patterns: false,
            pattern_min: 2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Signal {
    /// The sender finished in someone: this many ml.
    Finish(u16),
    /// The sender ate whoever is at their mouth.
    Eat { kind: VoreKind, digests: bool },
    Out,
    /// How far the one inside is digested, in percent.
    Digest(u8),
    Gone,
    /// The one inside struggles.
    Struggle,
    /// See [`code`].
    Name(u16),
    /// The server's number for the sender's panel, and for becoming partners.
    Share(u16),
    Partner(u16),
    /// The same two from "Auto share". Only an avatar that has it on too listens.
    AutoShare(u16),
    AutoPartner(u16),
    /// The server's number for a toy pattern that plays, said for as long as it does.
    Pattern(u16),
    /// What the sender is, right before a finish: its place in `Species::ALL`.
    Is(u16),
    /// A finish with this much arrived.
    Got(u16),
    /// Nobody said so: the same finish once more.
    FinishAgain(u16),
    /// The server's number for sharing how it goes with whoever finished in the sender.
    Carry(u16),
    /// The server's number for a wearer whose partners may be close. Kind 16.
    Together(u16),
    /// The sender milks whoever is close, gives them a treat, or says a command: see [`say`].
    Milk,
    Treat,
    Command(u16),
    /// The sender is in someone, or has someone in them. With their [`code`]: who it is with.
    Inside(u16),
    Taking(u16),
}

impl Signal {
    fn parts(self) -> (u32, u16) {
        match self {
            Self::Finish(ml) => (1, ml),
            Self::Eat { kind, digests } => (2, VoreKind::ALL.iter().position(|k| *k == kind).unwrap_or(0) as u16 | u16::from(digests) << 2),
            Self::Out => (3, 0),
            Self::Digest(p) => (4, p.into()),
            Self::Gone => (5, 0),
            Self::Struggle => (6, 0),
            Self::Name(n) => (7, n),
            Self::Share(n) => (8, n),
            Self::Partner(n) => (9, n),
            Self::AutoShare(n) => (10, n),
            Self::AutoPartner(n) => (11, n),
            Self::Pattern(n) => (12, n),
            Self::Milk => (13, 0),
            Self::Treat => (14, 0),
            Self::Command(n) => (15, n),
            Self::Together(n) => (16, n),
            Self::Is(n) => (17, n),
            Self::Got(n) => (18, n),
            Self::FinishAgain(n) => (19, n),
            Self::Carry(n) => (20, n),
            Self::Inside(n) => (24, n),
            Self::Taking(n) => (25, n),
        }
    }

    /// `None` for what a newer version says.
    fn of(kind: u32, value: u16) -> Option<Self> {
        Some(match kind {
            1 => Self::Finish(value),
            2 => Self::Eat { kind: *VoreKind::ALL.get(usize::from(value & 3))?, digests: value & 4 != 0 },
            3 => Self::Out,
            4 => Self::Digest(value.min(100) as u8),
            5 => Self::Gone,
            6 => Self::Struggle,
            7 => Self::Name(value),
            8 => Self::Share(value),
            9 => Self::Partner(value),
            10 => Self::AutoShare(value),
            11 => Self::AutoPartner(value),
            12 => Self::Pattern(value),
            13 => Self::Milk,
            14 => Self::Treat,
            15 => Self::Command(value),
            16 => Self::Together(value),
            17 => Self::Is(value),
            18 => Self::Got(value),
            19 => Self::FinishAgain(value),
            20 => Self::Carry(value),
            24 => Self::Inside(value),
            25 => Self::Taking(value),
            _ => return None,
        })
    }
}

/// A number for a display name. It only means something to who has the name already.
pub fn code(name: &str) -> u16 {
    let h = name.trim().bytes().fold(0x811c_9dc5_u32, |h, b| (h ^ u32::from(b)).wrapping_mul(0x0100_0193));
    (h ^ (h >> 16)) as u16
}

/// A number for a command. It only means something to who has one of that name.
pub fn say(command: &str) -> u16 {
    code(&command.trim().to_lowercase())
}

fn check(bits: u32) -> u32 {
    let mut crc = 0xa7_u32;
    for i in (0..22).rev() {
        let top = (crc >> 7 ^ bits >> i) & 1;
        crc = (crc << 1 & 0xff) ^ if top == 1 { 0x2f } else { 0 };
    }
    crc
}

/// 1 begins a message, then 2 and 3 take turns. 0 is silence.
fn mark(step: usize) -> u8 {
    match step {
        0 => 1,
        n if n % 2 == 1 => 2,
        _ => 3,
    }
}

fn pack(signal: Signal, flip: bool) -> [u8; STEPS] {
    let (kind, value) = signal.parts();
    let bits = u32::from(flip) << 21 | kind << 16 | u32::from(value);
    let all = bits << 8 | check(bits);
    std::array::from_fn(|i| mark(i) << 6 | (all >> (6 * (STEPS - 1 - i)) & 0x3f) as u8)
}

/// Sends one message after the other.
#[derive(Debug, Default)]
pub struct Voice {
    waiting: VecDeque<[u8; STEPS]>,
    step: usize,
    at: Option<i64>,
    flip: bool,
    now: u8,
}

impl Voice {
    /// False when too much is waiting.
    pub fn say(&mut self, signal: Signal) -> bool {
        if self.waiting.len() + TIMES > MAX_WAITING {
            return false;
        }
        self.flip = !self.flip;
        self.waiting.extend([pack(signal, self.flip); TIMES]);
        true
    }

    /// For what comes again anyway. It takes half as long, so others get a word in.
    pub fn say_once(&mut self, signal: Signal) {
        if self.waiting.is_empty() {
            self.flip = !self.flip;
            self.waiting.push_back(pack(signal, self.flip));
        }
    }

    pub fn busy(&self) -> bool {
        !self.waiting.is_empty()
    }

    /// Nothing is being said, and nothing waits.
    pub fn idle(&self) -> bool {
        self.waiting.is_empty()
    }

    pub fn hush(&mut self) {
        (self.waiting, self.step, self.at) = (VecDeque::new(), 0, None);
    }

    /// The contacts that should be on now, when that changed.
    pub fn tick(&mut self, now: i64) -> Option<u8> {
        if self.at.is_some_and(|t| (0..STEP_MS).contains(&(now - t))) {
            return None;
        }
        let next = match self.waiting.front() {
            Some(m) => {
                let byte = m[self.step];
                self.step += 1;
                if self.step == STEPS {
                    self.step = 0;
                    self.waiting.pop_front();
                }
                self.at = Some(now);
                byte
            }
            None => {
                self.at = None;
                0
            }
        };
        (std::mem::replace(&mut self.now, next) != next).then_some(next)
    }
}

/// Puts what the contacts feel together again.
#[derive(Debug, Default)]
pub struct Ear {
    byte: u8,
    since: i64,
    taken: u8,
    got: Vec<u8>,
    at: i64,
    heard: Vec<(u32, i64)>,
}

impl Ear {
    /// Someone is saying something.
    pub fn busy(&self) -> bool {
        self.byte != 0
    }

    /// Nobody close said anything for `ms`.
    pub fn quiet(&self, ms: i64, now: i64) -> bool {
        self.byte == 0 && now - self.since >= ms
    }

    pub fn hear(&mut self, byte: u8, now: i64) -> Option<Signal> {
        if byte != self.byte {
            (self.byte, self.since) = (byte, now);
            return None;
        }
        if byte == self.taken || now - self.since < STEADY_MS {
            return None;
        }
        self.taken = byte;
        let step = byte >> 6;
        if step == 1 {
            self.got.clear();
        } else if self.got.is_empty() || step != mark(self.got.len()) || now - self.at > LOST_MS {
            self.got.clear();
            return None;
        }
        self.at = now;
        self.got.push(byte & 0x3f);
        if self.got.len() < STEPS {
            return None;
        }
        let all = self.got.drain(..).fold(0_u32, |a, b| a << 6 | u32::from(b));
        let bits = all >> 8;
        if check(bits) != all & 0xff {
            return None;
        }
        self.heard.retain(|(_, t)| now - t < AGAIN_MS);
        if self.heard.iter().any(|(b, _)| *b == bits) {
            return None;
        }
        self.heard.push((bits, now));
        Signal::of(bits >> 16 & 0x1f, bits as u16)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [Signal; 13] = [
        Signal::Finish(0),
        Signal::Finish(u16::MAX),
        Signal::Eat { kind: VoreKind::Breast, digests: true },
        Signal::Eat { kind: VoreKind::Oral, digests: false },
        Signal::Out,
        Signal::Digest(75),
        Signal::Gone,
        Signal::Struggle,
        Signal::Name(0x1234),
        Signal::Pattern(0xbeef),
        Signal::Together(0xcafe),
        Signal::Inside(0x4321),
        Signal::Taking(0x8765),
    ];

    /// Two avatars: what one shows, the other sees `late` ms later, and not all contacts at once.
    fn talk(voice: &mut Voice, ear: &mut Ear, late: i64, now: &mut i64, secs: i64) -> Vec<Signal> {
        let (mut shown, mut before, mut heard) = (VecDeque::from([(i64::MIN, 0_u8)]), 0, Vec::new());
        for _ in 0..secs * 20 {
            *now += 50;
            if let Some(b) = voice.tick(*now) {
                shown.push_back((*now + late, b));
            }
            while shown.len() > 1 && shown[1].0 <= *now {
                before = shown.pop_front().unwrap().1;
            }
            let (at, b) = shown[0];
            let byte = if *now - at.max(0) < 50 { before & 0x0f | b & 0xf0 } else { b };
            heard.extend(ear.hear(byte, *now));
        }
        heard
    }

    #[test]
    fn everything_arrives_once_and_in_order() {
        let (mut v, mut e, mut now) = (Voice::default(), Ear::default(), 1_000_000);
        for s in ALL {
            assert!(v.say(s));
            assert_eq!(talk(&mut v, &mut e, 300, &mut now, 5), [s], "{s:?}");
        }
        assert_eq!(v.tick(now + 1_000), None, "silent again");
        assert_eq!(v.now, 0);
        for s in &ALL[..5] {
            assert!(v.say(*s));
        }
        assert_eq!(talk(&mut v, &mut e, 0, &mut now, 30), ALL[..5]);
        // The same again is another message.
        for _ in 0..2 {
            v.say(Signal::Struggle);
        }
        assert_eq!(talk(&mut v, &mut e, 100, &mut now, 12), [Signal::Struggle; 2]);
        assert!((0..20).map(|_| v.say(Signal::Out)).filter(|x| *x).count() == MAX_WAITING / TIMES);
        v.hush();
        assert!(talk(&mut v, &mut e, 0, &mut now, 3).is_empty());
    }

    #[test]
    fn a_lost_step_is_made_up_for_by_the_second_time() {
        let m = pack(Signal::Finish(700), true);
        for lost in 0..STEPS {
            let (mut e, mut now, mut heard) = (Ear::default(), 0, Vec::new());
            for (i, b) in m.iter().chain(&m).enumerate() {
                for _ in 0..8 {
                    now += 50;
                    if i != lost {
                        heard.extend(e.hear(*b, now));
                    }
                }
            }
            assert_eq!(heard, [Signal::Finish(700)], "without step {lost}");
        }
    }

    #[test]
    fn noise_and_two_at_once_say_nothing() {
        use rand::{rngs::StdRng, Rng, SeedableRng};
        let mut rng = StdRng::seed_from_u64(7);
        // One wrong contact in any step is always noticed.
        for s in ALL {
            for step in 0..STEPS {
                for bit in 0..6 {
                    let mut m = pack(s, false);
                    m[step] ^= 1 << bit;
                    let mut e = Ear::default();
                    let heard = m.iter().enumerate().flat_map(|(i, b)| (0..8).map(move |t| (*b, i as i64 * 400 + t * 50))).find_map(|(b, t)| e.hear(b, t));
                    assert_eq!(heard, None);
                }
            }
        }
        // Two people next to each other: their contacts add up. Of 300 pairs nearly none gets through wrong.
        let mut wrong = 0;
        for _ in 0..300 {
            let (a, b) = (Signal::Finish(rng.gen()), Signal::Name(rng.gen()));
            let (x, y) = (pack(a, rng.gen()), pack(b, rng.gen()));
            let mut e = Ear::default();
            for i in 0..STEPS {
                for t in 0..8 {
                    let heard = e.hear(x[i] | y[i], i as i64 * 400 + t * 50);
                    wrong += usize::from(heard.is_some_and(|h| h != a && h != b));
                }
            }
        }
        assert!(wrong <= 4, "{wrong}");
    }

    #[test]
    fn what_a_newer_version_says_is_left_out() {
        assert_eq!(Signal::of(31, 1), None);
        assert_eq!(Signal::of(2, 3), Some(Signal::Eat { kind: VoreKind::Anal, digests: false }));
        assert_eq!(Signal::of(4, 900), Some(Signal::Digest(100)));
        assert_ne!(code("Luna"), code("luna"));
        assert_eq!(code(" Luna "), code("Luna"));
    }
}
