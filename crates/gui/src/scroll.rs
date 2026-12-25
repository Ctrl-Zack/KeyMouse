const SAMPLES_LIT: u8 = 5;

#[derive(Debug, Default)]
pub struct Direction {
    notches: f32,
    lit_for: u8,
}

impl Direction {
    pub fn count(&self) -> i32 {
        self.notches.round() as i32
    }

    pub fn is_lit(&self) -> bool {
        self.lit_for > 0
    }

    fn update(&mut self, notches: f32) -> bool {
        let was_lit = self.is_lit();
        if notches > 0.0 {
            self.notches += notches;
            self.lit_for = SAMPLES_LIT;
            return true;
        }
        self.lit_for = self.lit_for.saturating_sub(1);
        was_lit != self.is_lit()
    }
}

#[derive(Debug, Default)]
pub struct ScrollActivity {
    pub up: Direction,
    pub down: Direction,
}

impl ScrollActivity {
    pub fn update(&mut self, up: f32, down: f32) -> bool {
        let up_changed = self.up.update(up);
        let down_changed = self.down.update(down);
        up_changed || down_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_every_notch_and_fades() {
        let mut scroll = ScrollActivity::default();
        assert!(!scroll.update(0.0, 0.0));
        assert!(scroll.update(1.0, 0.0));
        assert!(scroll.update(1.0, 0.0));
        assert_eq!((scroll.up.count(), scroll.down.count()), (2, 0));
        assert!(scroll.up.is_lit() && !scroll.down.is_lit());
        for _ in 1..SAMPLES_LIT {
            assert!(!scroll.update(0.0, 0.0));
        }
        assert!(scroll.update(0.0, 0.0));
        assert!(!scroll.up.is_lit());
        assert_eq!(scroll.up.count(), 2);
    }
}
