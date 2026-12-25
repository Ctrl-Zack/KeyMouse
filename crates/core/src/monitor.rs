use std::time::Duration;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{limit_mouse_updates, stop_raw_mouse_input, Monitor};

pub const SAMPLE_PERIOD: Duration = Duration::from_millis(50);
const LONGEST_MOVING_GAP: Duration = Duration::from_millis(40);
const FEWEST_INTERVALS: u32 = 3;
const VERTICAL_WHEEL: u16 = 0x0400;
const WHEEL_NOTCH: f32 = 120.0;

pub const LEFT: u8 = 1;
pub const RIGHT: u8 = 2;
pub const MIDDLE: u8 = 4;
pub const BACK: u8 = 8;
pub const FORWARD: u8 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Sample {
    pub rate_hz: Option<f32>,
    pub counts_per_second: f32,
    pub buttons: u8,
    pub scroll_up: f32,
    pub scroll_down: f32,
}

#[derive(Debug, Default)]
struct Meter {
    last_sample: Duration,
    next_due: Duration,
    last_report: Option<Duration>,
    intervals: u32,
    moving_time: Duration,
    distance: f32,
    buttons: u8,
    scroll_up: f32,
    scroll_down: f32,
}

impl Meter {
    fn report(&mut self, now: Duration, dx: i32, dy: i32, button_flags: u16, wheel: i16) {
        if (dx, dy) != (0, 0) {
            self.movement(now, dx, dy);
        }
        if button_flags & VERTICAL_WHEEL != 0 {
            let notches = f32::from(wheel) / WHEEL_NOTCH;
            self.scroll_up += notches.max(0.0);
            self.scroll_down += (-notches).max(0.0);
        }
        for button in 0..5 {
            if button_flags & (1 << (button * 2)) != 0 {
                self.buttons |= 1 << button;
            }
            if button_flags & (2 << (button * 2)) != 0 {
                self.buttons &= !(1 << button);
            }
        }
    }

    fn movement(&mut self, now: Duration, dx: i32, dy: i32) {
        if let Some(last) = self.last_report {
            let gap = now.saturating_sub(last);
            if gap <= LONGEST_MOVING_GAP {
                self.intervals += 1;
                self.moving_time += gap;
            }
        }
        self.last_report = Some(now);
        self.distance += (dx as f32).hypot(dy as f32);
    }

    fn sample(&mut self, now: Duration) -> Option<Sample> {
        if now < self.next_due.max(SAMPLE_PERIOD) {
            return None;
        }
        let elapsed = now - self.last_sample;
        let measurable = self.intervals >= FEWEST_INTERVALS && !self.moving_time.is_zero();
        let sample = Sample {
            rate_hz: measurable.then(|| self.intervals as f32 / self.moving_time.as_secs_f32()),
            counts_per_second: self.distance / elapsed.as_secs_f32(),
            buttons: self.buttons,
            scroll_up: std::mem::take(&mut self.scroll_up),
            scroll_down: std::mem::take(&mut self.scroll_down),
        };
        self.last_sample = now;
        let following = self.next_due.max(SAMPLE_PERIOD) + SAMPLE_PERIOD;
        self.next_due = if following > now { following } else { now + SAMPLE_PERIOD };
        self.intervals = 0;
        self.moving_time = Duration::ZERO;
        self.distance = 0.0;
        Some(sample)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moving(hz: u32, reports: u32) -> Option<f32> {
        let mut meter = Meter::default();
        for i in 0..reports {
            meter.report(Duration::from_secs(1) * i / hz, 3, 4, 0, 0);
        }
        meter.sample(SAMPLE_PERIOD).unwrap().rate_hz
    }

    #[test]
    fn measures_every_supported_rate() {
        for hz in [125, 250, 500, 1000] {
            let measured = moving(hz, hz / 20).unwrap();
            assert!((measured - hz as f32).abs() < 1.0, "{hz}: {measured}");
        }
    }

    #[test]
    fn resting_mouse_has_no_rate() {
        assert_eq!(moving(1000, 0), None);
        assert_eq!(moving(1000, 2), None);
    }

    #[test]
    fn pause_does_not_lower_the_rate() {
        let mut meter = Meter::default();
        for ms in (0..10).chain(60..90) {
            meter.report(Duration::from_millis(ms), 1, 0, 0, 0);
        }
        let rate = meter.sample(SAMPLE_PERIOD * 2).unwrap().rate_hz.unwrap();
        assert!((rate - 1000.0).abs() < 1.0, "{rate}");
    }

    #[test]
    fn speed_and_period_reset() {
        let mut meter = Meter::default();
        meter.report(Duration::from_millis(1), 30, 40, 0, 0);
        assert_eq!(meter.sample(SAMPLE_PERIOD / 2), None);
        assert_eq!(meter.sample(SAMPLE_PERIOD).unwrap().counts_per_second, 1000.0);
        assert_eq!(meter.sample(SAMPLE_PERIOD * 2).unwrap().counts_per_second, 0.0);
    }

    #[test]
    fn late_samples_do_not_slow_the_graph() {
        let mut meter = Meter::default();
        let ticks = (0..=1000).step_by(16).map(Duration::from_millis);
        let samples = ticks.filter_map(|now| meter.sample(now)).count();
        assert_eq!(samples, 19);
    }

    #[test]
    fn buttons_stay_down_until_released() {
        let mut meter = Meter::default();
        meter.report(Duration::ZERO, 0, 0, 0x001 | 0x100, 0);
        assert_eq!(meter.sample(SAMPLE_PERIOD).unwrap().buttons, LEFT | FORWARD);
        meter.report(Duration::ZERO, 0, 0, 0x002, 0);
        assert_eq!(meter.sample(SAMPLE_PERIOD * 2).unwrap().buttons, FORWARD);
    }

    #[test]
    fn wheel_counts_notches_without_faking_a_rate() {
        let mut meter = Meter::default();
        for ms in [0, 10, 20, 30, 40] {
            meter.report(Duration::from_millis(ms), 0, 0, VERTICAL_WHEEL, 120);
        }
        meter.report(Duration::from_millis(45), 0, 0, VERTICAL_WHEEL, -240);
        let sample = meter.sample(SAMPLE_PERIOD).unwrap();
        assert_eq!((sample.scroll_up, sample.scroll_down), (5.0, 2.0));
        assert_eq!(sample.rate_hz, None);
        assert_eq!(meter.sample(SAMPLE_PERIOD * 2).unwrap().scroll_up, 0.0);
    }
}
