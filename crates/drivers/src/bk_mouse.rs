//! Mice using the "BK" protocol, such as the IGNIX F5V2.
//! Format notes: docs/protocols/bk-mouse.md

use kmcore::{Error, Result, Transport};
use std::time::Duration;

mod connect;
mod settings;
pub use connect::{open_f5v2, Link};
pub use settings::Settings;

pub const MODEL_F5V2: u8 = 174;

pub const DPI: Report = Report { id: 0x04, len: 56, sum_at: Some(50) };
pub const LIGHT: Report = Report { id: 0x05, len: 15, sum_at: Some(11) };
pub const RATE: Report = Report { id: 0x06, len: 9, sum_at: None };
pub const BUTTONS: Report = Report { id: 0x08, len: 59, sum_at: Some(57) };
pub const PROFILE: Report = Report { id: 0x0c, len: 9, sum_at: None };

const READ_REQUEST: u8 = 0xa0;
const EVENT_REPORT: u8 = 0x03;
const EVENT_ACK: u8 = 0x50;

#[derive(Debug, Clone, Copy)]
pub struct Report {
    pub id: u8,
    pub len: usize,
    sum_at: Option<usize>,
}

/// One config report exactly as read from the device. Setters change only the
/// bytes they own, so bytes we do not understand are written back untouched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block(Vec<u8>);

impl Block {
    /// Strict on purpose: the mouse occasionally answers with a stale header.
    pub fn parse(report: Report, profile: u8, raw: &[u8]) -> Result<Self> {
        let bad = |what| Err(Error::Protocol(format!("report {:#04x}: bad {what}", report.id)));
        if raw.len() < report.len || raw[..3] != [report.id, report.len as u8, profile] {
            return bad("header");
        }
        let block = Block(raw[..report.len].to_vec());
        if let Some(at) = report.sum_at {
            if block.0[at..at + 2] != block.sum(at) {
                return bad("checksum");
            }
        }
        Ok(block)
    }

    fn sum(&self, end: usize) -> [u8; 2] {
        self.0[3..end].iter().map(|&b| u16::from(b)).sum::<u16>().to_be_bytes()
    }

    pub fn bytes(&self) -> &[u8] {
        &self.0
    }

    fn seal(&mut self, report: Report, profile: u8) {
        self.0[1] = report.len as u8;
        self.0[2] = profile;
        if let Some(at) = report.sum_at {
            let sum = self.sum(at);
            self.0[at..at + 2].copy_from_slice(&sum);
        }
    }
}

pub type Rgb = [u8; 3];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dpi {
    pub stages: Vec<u16>,
    /// Zero-based.
    pub active: usize,
    pub angle_snapping: bool,
    pub ripple_control: bool,
}

impl Dpi {
    pub const MIN: u16 = 50;
    pub const MAX: u16 = 30_000;
    pub const STEP: u16 = 50;
    pub const MAX_STAGES: usize = 6;

    pub fn decode(b: &Block) -> Result<Self> {
        let b = b.bytes();
        let count = b[5].count_ones() as usize;
        let active = usize::from(b[24]).wrapping_sub(1);
        if active >= count {
            return Err(Error::Protocol(format!("DPI stage {} of {count}", b[24])));
        }
        Ok(Dpi {
            stages: (0..count).map(|i| u16::from_le_bytes([b[8 + i], b[16 + i]])).collect(),
            active,
            angle_snapping: b[3] != 0,
            ripple_control: b[4] != 0,
        })
    }

    pub fn encode(&self, b: &mut Block) -> Result<()> {
        let n = self.stages.len();
        if n == 0 || n > Self::MAX_STAGES {
            return Err(Error::Invalid(format!("{n} DPI stages")));
        }
        if self.active >= n {
            return Err(Error::Invalid(format!("active DPI stage {}", self.active + 1)));
        }
        for &v in &self.stages {
            if !(Self::MIN..=Self::MAX).contains(&v) || v % Self::STEP != 0 {
                return Err(Error::Invalid(format!("DPI {v}")));
            }
        }
        b.0[3] = self.angle_snapping.into();
        b.0[4] = self.ripple_control.into();
        b.0[5] = ((1u16 << n) - 1) as u8;
        for (i, v) in self.stages.iter().enumerate() {
            let [lo, hi] = v.to_le_bytes();
            b.0[8 + i] = lo;
            b.0[16 + i] = hi;
        }
        b.0[24] = self.active as u8 + 1;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LightMode {
    Static = 0,
    Breathing = 1,
    SingleColorCycle = 2,
    RainbowCycle = 3,
    Marquee = 4,
    Flow = 5,
    Apm = 6,
    Off = 7,
}

impl LightMode {
    pub const ALL: [LightMode; 8] = [
        Self::Static,
        Self::Breathing,
        Self::SingleColorCycle,
        Self::RainbowCycle,
        Self::Marquee,
        Self::Flow,
        Self::Apm,
        Self::Off,
    ];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Light {
    pub mode: LightMode,
    pub speed: u8,
    pub brightness: u8,
    pub color: Rgb,
    /// In half minutes.
    pub light_sleep_half_min: u8,
    pub deep_sleep_min: u8,
    pub debounce_ms: u8,
}

impl Light {
    pub fn decode(b: &Block) -> Result<Self> {
        let b = b.bytes();
        let mode = LightMode::ALL
            .get(usize::from(b[3] >> 4))
            .copied()
            .ok_or_else(|| Error::Protocol(format!("light mode {}", b[3] >> 4)))?;
        Ok(Light {
            mode,
            speed: b[4] & 0x0f,
            brightness: b[5] & 0x0f,
            color: [b[6], b[7], b[8]],
            light_sleep_half_min: b[9],
            deep_sleep_min: (b[4] & 0xf0) | (b[5] >> 4),
            debounce_ms: b[10].saturating_mul(2),
        })
    }

    pub fn encode(&self, b: &mut Block) -> Result<()> {
        if self.speed > 15 || self.brightness > 15 {
            return Err(Error::Invalid("light speed or brightness above 15".into()));
        }
        if !DEBOUNCE_MS.contains(&self.debounce_ms) {
            return Err(Error::Invalid(format!("debounce {} ms", self.debounce_ms)));
        }
        if !(1..=60).contains(&self.light_sleep_half_min) || !(1..=30).contains(&self.deep_sleep_min) {
            return Err(Error::Invalid("sleep time".into()));
        }
        b.0[3] = ((self.mode as u8) << 4) | (b.0[3] & 0x0f);
        b.0[4] = (self.deep_sleep_min & 0xf0) | self.speed;
        b.0[5] = (self.deep_sleep_min << 4) | self.brightness;
        b.0[6..9].copy_from_slice(&self.color);
        b.0[9] = self.light_sleep_half_min;
        b.0[10] = self.debounce_ms / 2;
        Ok(())
    }
}

/// Values the vendor app offers.
pub const DEBOUNCE_MS: [u8; 9] = [4, 6, 8, 10, 12, 14, 16, 18, 20];
pub const LIGHT_SLEEP_HALF_MIN: [u8; 9] = [1, 2, 4, 6, 10, 20, 30, 40, 60];
pub const DEEP_SLEEP_MIN: [u8; 8] = [1, 2, 3, 5, 10, 15, 20, 30];

pub const RATES_HZ: [u16; 4] = [125, 250, 500, 1000];

pub fn decode_rate(b: &Block) -> Result<u16> {
    match b.bytes()[3..5] {
        [v @ (1 | 2 | 4 | 8), inverse] if inverse == !v => Ok(1000 / u16::from(v)),
        _ => Err(Error::Protocol("polling rate code".into())),
    }
}

pub fn encode_rate(hz: u16, b: &mut Block) -> Result<()> {
    if !RATES_HZ.contains(&hz) {
        return Err(Error::Invalid(format!("polling rate {hz} Hz")));
    }
    b.0[3] = (1000 / hz) as u8;
    b.0[4] = !b.0[3];
    Ok(())
}

/// Physical buttons, by slot in the button report.
pub const BUTTON_SLOTS: [(&str, usize); 5] =
    [("Left", 0), ("Right", 1), ("Middle", 2), ("Back", 3), ("Forward", 4)];

/// What a button does: action type plus two parameters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Action(pub [u8; 3]);

impl Action {
    pub const LEFT_CLICK: Action = Action([2, 0, 0]);

    /// `modifiers`: Ctrl 1, Shift 2, Alt 4, Win 8. `usage`: HID keyboard usage.
    pub fn key(modifiers: u8, usage: u8) -> Action {
        Action([17, modifiers, usage])
    }
}

/// Actions without parameters.
pub const ACTIONS: [(&str, u8); 33] = [
    ("Disabled", 1),
    ("Left click", 2),
    ("Right click", 3),
    ("Middle click", 4),
    ("Back", 5),
    ("Forward", 6),
    ("Double click", 7),
    ("Scroll up", 9),
    ("Scroll down", 10),
    ("Scroll left", 11),
    ("Scroll right", 12),
    ("DPI cycle", 13),
    ("DPI up", 14),
    ("DPI down", 15),
    ("Sniper", 16),
    ("Media player", 21),
    ("Previous track", 22),
    ("Next track", 23),
    ("Play / pause", 24),
    ("Stop", 25),
    ("Mute", 26),
    ("Volume up", 27),
    ("Volume down", 28),
    ("Calculator", 29),
    ("Email", 30),
    ("Browser favorites", 31),
    ("Browser forward", 32),
    ("Browser back", 33),
    ("Browser stop", 34),
    ("My computer", 35),
    ("Browser refresh", 36),
    ("Browser home", 37),
    ("Browser search", 38),
];

pub fn action(b: &Block, slot: usize) -> Action {
    let at = 3 + slot * 3;
    Action([b.0[at], b.0[at + 1], b.0[at + 2]])
}

pub fn set_action(b: &mut Block, slot: usize, a: Action) -> Result<()> {
    if !BUTTON_SLOTS.iter().any(|&(_, s)| s == slot) {
        return Err(Error::Invalid(format!("button slot {slot}")));
    }
    let known = (a.0[0] == 17 && a.0[1] < 16 && a.0[2] != 0)
        || (ACTIONS.iter().any(|&(_, t)| t == a.0[0]) && a.0[1..] == [0, 0]);
    if !known {
        return Err(Error::Invalid(format!("button action {:?}", a.0)));
    }
    b.0[3 + slot * 3..6 + slot * 3].copy_from_slice(&a.0);
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Battery { percent: u8, charging: bool },
    DpiStage(u8),
    Ack { report: u8, status: u8 },
    Other,
}

/// Returns the model ID and the event. The model ID also identifies which
/// mouse is behind the shared 2.4G receiver.
pub fn decode_event(raw: &[u8]) -> Option<(u8, Event)> {
    let &[EVENT_REPORT, model, kind, a, b, ..] = raw else { return None };
    let event = match kind {
        0x40 | 0x41 => Event::Battery { percent: b.min(100), charging: a == 3 },
        0x10 => Event::DpiStage(a),
        EVENT_ACK => Event::Ack { report: b, status: a },
        _ => Event::Other,
    };
    Some((model, event))
}

pub struct Mouse<T> {
    io: T,
}

impl<T: Transport> Mouse<T> {
    pub fn new(io: T) -> Self {
        Mouse { io }
    }

    pub fn active_profile(&mut self) -> Result<u8> {
        match self.read(PROFILE, 1)?.bytes()[3] {
            p @ 1..=5 => Ok(p),
            p => Err(Error::Protocol(format!("profile {p}"))),
        }
    }

    /// Reading never changes settings, so failures are simply retried. The
    /// mouse refuses requests that arrive too soon after the previous one.
    pub fn read(&mut self, report: Report, profile: u8) -> Result<Block> {
        let mut result = self.try_read(report, profile);
        for _ in 0..3 {
            if result.is_ok() {
                break;
            }
            self.io.sleep(Duration::from_millis(300));
            result = self.try_read(report, profile);
        }
        result
    }

    fn try_read(&mut self, report: Report, profile: u8) -> Result<Block> {
        let mut request = [0u8; 8];
        request[0] = READ_REQUEST;
        request[1] = report.id;
        request[2] = report.len as u8;
        request[4] = profile;
        self.io.set_feature(&request)?;
        for _ in 0..8 {
            self.io.sleep(Duration::from_millis(100));
            // The mouse may refuse this poll while it is still preparing data.
            let ready = self.io.get_feature(READ_REQUEST);
            if ready.is_ok_and(|r| r.get(1) == Some(&1)) {
                self.io.sleep(Duration::from_millis(50));
                return Block::parse(report, profile, &self.io.get_feature(report.id)?);
            }
        }
        Err(Error::Timeout("mouse settings"))
    }

    /// Writes a block, waits for the device to accept it, then verifies it.
    pub fn write(&mut self, report: Report, profile: u8, mut block: Block) -> Result<Block> {
        if report.id == BUTTONS.id
            && !BUTTON_SLOTS.iter().any(|&(_, s)| action(&block, s) == Action::LEFT_CLICK)
        {
            return Err(Error::Invalid("one button must stay left click".into()));
        }
        block.seal(report, profile);
        while self.io.read_event(Duration::ZERO)?.is_some() {}
        self.io.set_feature(block.bytes())?;
        self.wait_for_ack(report.id)?;
        let stored = self.read(report, profile)?;
        if stored.bytes()[3..] != block.bytes()[3..] {
            return Err(Error::Mismatch { report: report.id });
        }
        Ok(stored)
    }

    /// Pending event, if any. Does not wait.
    pub fn poll_event(&mut self) -> Result<Option<(u8, Event)>> {
        Ok(self.io.read_event(Duration::ZERO)?.as_deref().and_then(decode_event))
    }

    fn wait_for_ack(&mut self, id: u8) -> Result<()> {
        for _ in 0..15 {
            let Some(raw) = self.io.read_event(Duration::from_millis(100))? else { continue };
            if let Some((_, Event::Ack { report, status })) = decode_event(&raw) {
                if report == id {
                    return match status {
                        0 => Ok(()),
                        status => Err(Error::Rejected { report, status }),
                    };
                }
            }
        }
        Err(Error::Timeout("confirmation from the mouse"))
    }
}

#[cfg(test)]
mod tests;
