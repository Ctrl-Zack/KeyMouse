use super::*;
use kmcore::hid::{self, Hid, Match};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Usb,
    Receiver,
}

const LINKS: [(Link, u16); 2] = [(Link::Usb, 0x22ae), (Link::Receiver, 0xfa60)];

fn interface(pid: u16, usage_page: u16) -> Match {
    Match { vid: 0x1d57, pid, usage_page, usage: 0 }
}

/// Opens an F5V2, preferring the cable. The receiver's USB ID is shared by
/// other models, so there the mouse must name itself before we talk to it.
pub fn open_f5v2() -> Result<(Link, Mouse<Hid>)> {
    let api = hid::api()?;
    let (link, pid) = LINKS
        .into_iter()
        .find(|&(_, pid)| hid::is_present(&api, interface(pid, 0x0b)))
        .ok_or_else(|| Error::Io("IGNIX F5V2 not connected".into()))?;
    let mut io = Hid::open(&api, interface(pid, 0x0b), interface(pid, 0x0a))?;
    if link == Link::Receiver {
        identify(&mut io)?;
    }
    Ok((link, Mouse::new(io)))
}

fn identify(io: &mut impl Transport) -> Result<()> {
    for _ in 0..60 {
        if let Some(raw) = io.read_event(Duration::from_millis(100))? {
            match decode_event(&raw) {
                Some((MODEL_F5V2, _)) => return Ok(()),
                Some((other, _)) => {
                    return Err(Error::Protocol(format!("unsupported mouse model {other}")))
                }
                None => {}
            }
        }
    }
    Err(Error::Timeout("the wireless mouse to identify itself (move it to wake it)"))
}
