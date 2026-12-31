//! The books of another PC of the wearer, from the website, in place of the ones here (SPEC "Sync to the website").

use super::Engine;

pub struct Books {
    pub sps: crate::spstats::Book,
    pub vore: crate::vore::Book,
    pub pregnancy: crate::pregnancy::Book,
    pub kinks: crate::kink::Book,
    pub close: crate::close::Book,
    pub bodies: crate::seen::Book,
}

impl Engine {
    pub fn take_books(&mut self, mut new: Books) {
        // What was moved on the avatars here still has to go back.
        for (avatar, was) in std::mem::take(&mut self.vore.book.was) {
            let to = new.vore.was.entry(avatar).or_default();
            was.into_iter().for_each(|(name, own)| {
                to.entry(name).or_insert(own);
            });
        }
        new.pregnancy.grown.append(&mut self.preg.book.grown);
        self.sps_swap(new.sps);
        self.balls_forget();
        self.set_vore_book(new.vore);
        self.vore.live.rev = self.vore.live.rev.wrapping_add(1);
        self.set_kink_book(new.kinks);
        self.preg_swap(new.pregnancy);
        self.set_close_book(new.close);
        self.set_seen(new.bodies);
        // The server hears of the pregnancies that are shared again.
        self.carry_unsent();
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::ready;
    use super::*;

    #[test]
    fn what_was_moved_here_still_goes_back() {
        let mut e = ready();
        e.vore.book.was.entry("avtr_a".into()).or_default().insert("Belly".into(), 0.25);
        e.preg.book.grown.insert("avtr_a".into());
        let mut vore = crate::vore::Book::default();
        vore.most = 4;
        vore.was.entry("avtr_a".into()).or_default().insert("Belly".into(), 0.5);
        vore.was.entry("avtr_b".into()).or_default().insert("Belly".into(), 0.5);
        let sps = crate::spstats::Book { synced: 9, ..Default::default() };
        let rev = e.sps.live.rev;
        e.take_books(Books { sps, vore, pregnancy: Default::default(), kinks: Default::default(), close: Default::default(), bodies: Default::default() });
        assert_eq!((e.vore.book.most, e.sps.book.synced), (4, 9));
        assert_eq!((e.vore.book.was["avtr_a"]["Belly"], e.vore.book.was.len()), (0.5, 2));
        assert!(e.preg.book.grown.contains("avtr_a") && e.sps.live.rev != rev);
    }
}
