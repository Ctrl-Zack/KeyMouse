use super::*;
use std::collections::{HashMap, VecDeque};

fn blank(r: Report) -> Block {
    let mut b = Block(vec![0; r.len]);
    b.0[0] = r.id;
    b.seal(r, 1);
    b
}

/// Behaves like the mouse: stores writes, acknowledges them, serves reads.
#[derive(Default)]
struct Fake {
    stored: HashMap<u8, Vec<u8>>,
    events: VecDeque<Vec<u8>>,
    writes: usize,
    ack_status: u8,
    drop_writes: bool,
}

impl Transport for &mut Fake {
    fn set_feature(&mut self, r: &[u8]) -> Result<()> {
        if r[0] != READ_REQUEST {
            self.writes += 1;
            if !self.drop_writes {
                self.stored.insert(r[0], r.to_vec());
            }
            let status = self.ack_status;
            self.events.push_back(vec![3, MODEL_F5V2, 0x50, status, r[0]]);
        }
        Ok(())
    }
    fn get_feature(&mut self, id: u8) -> Result<Vec<u8>> {
        if id == READ_REQUEST {
            return Ok(vec![READ_REQUEST, 1]);
        }
        let mut r = self.stored.get(&id).cloned().ok_or(Error::Io("missing".into()))?;
        r.resize(64, 0);
        Ok(r)
    }
    fn read_event(&mut self, _: Duration) -> Result<Option<Vec<u8>>> {
        Ok(self.events.pop_front())
    }
    fn sleep(&mut self, _: Duration) {}
}

#[test]
fn dpi_round_trip_and_checksum() {
    let dpi = Dpi { stages: vec![800, 1200, 30_000], active: 1, angle_snapping: true, ripple_control: false };
    let mut b = blank(DPI);
    dpi.encode(&mut b).unwrap();
    b.seal(DPI, 1);
    assert_eq!(Dpi::decode(&b).unwrap(), dpi);
    assert_eq!(&b.0[8..11], &[0x20, 0xb0, 0x30]);
    assert_eq!(&b.0[16..19], &[0x03, 0x04, 0x75]);
    let sum: u16 = b.0[3..50].iter().map(|&x| x as u16).sum();
    assert_eq!(b.0[50..52], sum.to_be_bytes());
}

#[test]
fn unknown_bytes_survive() {
    let mut b = blank(DPI);
    b.0[25] = 0xab;
    b.0[49] = 2;
    let dpi = Dpi { stages: vec![800], active: 0, angle_snapping: false, ripple_control: false };
    dpi.encode(&mut b).unwrap();
    assert_eq!((b.0[25], b.0[49]), (0xab, 2));
}

#[test]
fn bad_dpi_is_refused() {
    for (stages, active) in [(vec![], 0), (vec![25], 0), (vec![825], 0), (vec![30_050], 0), (vec![800], 1), (vec![800; 7], 0)] {
        let dpi = Dpi { stages, active, angle_snapping: false, ripple_control: false };
        assert!(matches!(dpi.encode(&mut blank(DPI)), Err(Error::Invalid(_))));
    }
}

#[test]
fn light_round_trip() {
    let light = Light {
        mode: LightMode::Off, speed: 2, brightness: 8, color: [255, 1, 2],
        light_sleep_half_min: 1, deep_sleep_min: 30, debounce_ms: 8,
    };
    let mut b = blank(LIGHT);
    light.encode(&mut b).unwrap();
    assert_eq!(Light::decode(&b).unwrap(), light);
}

#[test]
fn rate_codes() {
    for (hz, code) in [(1000, 1), (500, 2), (250, 4), (125, 8)] {
        let mut b = blank(RATE);
        encode_rate(hz, &mut b).unwrap();
        assert_eq!(b.0[3..5], [code, !code]);
        assert_eq!(decode_rate(&b).unwrap(), hz);
    }
    assert!(encode_rate(8000, &mut blank(RATE)).is_err());
}

#[test]
fn events_from_the_vendor_log() {
    let battery = Event::Battery { percent: 100, charging: true };
    assert_eq!(decode_event(&[3, 0xae, 0x41, 3, 0x64]), Some((MODEL_F5V2, battery)));
    let ack = Event::Ack { report: 4, status: 0 };
    assert_eq!(decode_event(&[3, 0xae, 0x50, 0, 4]), Some((MODEL_F5V2, ack)));
    assert_eq!(decode_event(&[3, 0xae]), None);
}

#[test]
fn write_verifies_and_reports_failures() {
    let mut rate = blank(RATE);
    encode_rate(500, &mut rate).unwrap();

    let mut ok = Fake::default();
    let stored = Mouse::new(&mut ok).write(RATE, 1, rate.clone()).unwrap();
    assert_eq!(decode_rate(&stored).unwrap(), 500);

    let mut rejects = Fake { ack_status: 1, ..Default::default() };
    let e = Mouse::new(&mut rejects).write(RATE, 1, rate.clone());
    assert_eq!(e, Err(Error::Rejected { report: 6, status: 1 }));

    let mut ignores = Fake { drop_writes: true, ..Default::default() };
    ignores.stored.insert(6, blank(RATE).0);
    let e = Mouse::new(&mut ignores).write(RATE, 1, rate);
    assert_eq!(e, Err(Error::Mismatch { report: 6 }));
}

#[test]
fn losing_left_click_sends_nothing() {
    let mut b = blank(BUTTONS);
    set_action(&mut b, 0, Action::key(1, 6)).unwrap();
    let mut io = Fake::default();
    assert!(matches!(Mouse::new(&mut io).write(BUTTONS, 1, b), Err(Error::Invalid(_))));
    assert_eq!(io.writes, 0);
}

fn hex(s: &str) -> Vec<u8> {
    s.split(' ').map(|b| u8::from_str_radix(b, 16).unwrap()).collect()
}

// Read from a real F5V2.
const REAL_DPI: &str = "04 38 01 00 01 3f 00 00 20 b0 60 80 c0 00 00 00 03 04 09 0c 12 19 00 00 01 ff 00 00 00 ff 00 00 00 ff ff ff 00 00 ff ff ff 00 ff 00 00 00 00 00 00 02 0b f1 00 00 00 00";
const REAL_LIGHT: &str = "05 0f 01 00 03 58 00 ff 00 01 04 01 5f 00 00";
const REAL_BUTTONS: &str = "08 3b 01 02 00 00 03 00 00 04 00 00 05 00 00 06 00 00 00 00 00 00 00 00 00 00 00 0d 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 09 00 00 0a 00 00 00 34";

#[test]
fn real_packets_decode_and_re_encode_identically() {
    let mut b = Block::parse(DPI, 1, &hex(REAL_DPI)).unwrap();
    let dpi = Dpi::decode(&b).unwrap();
    assert_eq!(dpi.stages, [800, 1200, 2400, 3200, 4800, 6400]);
    assert_eq!((dpi.active, dpi.angle_snapping, dpi.ripple_control), (0, false, true));
    dpi.encode(&mut b).unwrap();
    b.seal(DPI, 1);
    assert_eq!(b.0, hex(REAL_DPI));

    let mut b = Block::parse(LIGHT, 1, &hex(REAL_LIGHT)).unwrap();
    let light = Light::decode(&b).unwrap();
    assert_eq!((light.speed, light.brightness, light.color), (3, 8, [0, 255, 0]));
    assert_eq!((light.light_sleep_half_min, light.deep_sleep_min, light.debounce_ms), (1, 5, 8));
    light.encode(&mut b).unwrap();
    b.seal(LIGHT, 1);
    assert_eq!(b.0, hex(REAL_LIGHT));

    let b = Block::parse(BUTTONS, 1, &hex(REAL_BUTTONS)).unwrap();
    let types: Vec<u8> = (0..5).map(|slot| action(&b, slot).0[0]).collect();
    assert_eq!(types, [2, 3, 4, 5, 6]);
}

#[test]
fn stale_header_seen_on_real_mouse_is_refused() {
    assert!(Block::parse(RATE, 1, &hex("05 09 02 01 fe 00 00 00 00")).is_err());
    assert!(Block::parse(RATE, 1, &hex("06 09 01 01 fe 00 00 00 00")).is_ok());
}

#[test]
fn settings_write_only_what_changed() {
    let mut io = Fake::default();
    let mut rate = blank(RATE);
    encode_rate(1000, &mut rate).unwrap();
    let mut profile = blank(PROFILE);
    profile.0[3] = 1;
    for b in [hex(REAL_DPI), hex(REAL_LIGHT), hex(REAL_BUTTONS), rate.0, profile.0] {
        io.stored.insert(b[0], b);
    }
    let before = Mouse::new(&mut io).read_settings().unwrap();
    assert_eq!(Mouse::new(&mut io).write_settings(&before).unwrap(), before);
    assert_eq!(io.writes, 0);

    let mut after = before.clone();
    after.dpi.stages = vec![400, 1600];
    after.buttons[4] = Action::key(1, 6);
    assert_eq!(Mouse::new(&mut io).write_settings(&after).unwrap(), after);
    assert_eq!(io.writes, 2);

    // One bad value means nothing at all is sent.
    let mut bad = after.clone();
    bad.rate_hz = 500;
    bad.light.debounce_ms = 5;
    assert!(Mouse::new(&mut io).write_settings(&bad).is_err());
    assert_eq!(io.writes, 2);
}
