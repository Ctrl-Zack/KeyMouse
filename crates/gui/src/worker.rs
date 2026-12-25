//! Owns the device. Runs on its own thread so USB waits never freeze the UI.

use drivers::bk_mouse::{open_f5v2, Event, Link, Settings};
use kmcore::Error;
use std::{
    sync::mpsc::{Receiver, RecvTimeoutError},
    time::Duration,
};

pub enum Update {
    Disconnected(String),
    Loaded(Link, Settings),
    Applied(Settings),
    /// Nothing or only part was stored; `Some` is what the mouse holds now.
    ApplyFailed(String, Option<Settings>),
    Battery { percent: u8, charging: bool },
    DpiStage(usize),
}

/// Runs until the UI drops its sender.
pub fn run(requests: Receiver<Settings>, send: impl Fn(Update)) {
    let mut last_error = String::new();
    loop {
        match open_f5v2().and_then(|(link, mut m)| m.read_settings().map(|s| (link, m, s))) {
            Ok((link, mut mouse, settings)) => {
                last_error.clear();
                send(Update::Loaded(link, settings));
                loop {
                    match requests.recv_timeout(Duration::from_millis(500)) {
                        Ok(wanted) => match mouse.write_settings(&wanted) {
                            Ok(stored) => send(Update::Applied(stored)),
                            Err(e) => {
                                let now = mouse.read_settings().ok();
                                send(Update::ApplyFailed(e.to_string(), now));
                            }
                        },
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                    let lost = loop {
                        match mouse.poll_event() {
                            Ok(Some((_, Event::Battery { percent, charging }))) => {
                                send(Update::Battery { percent, charging });
                            }
                            Ok(Some((_, Event::DpiStage(n @ 1..)))) => {
                                send(Update::DpiStage(usize::from(n) - 1));
                            }
                            Ok(Some(_)) => {}
                            Ok(None) => break false,
                            Err(_) => break true,
                        }
                    };
                    if lost {
                        send(Update::Disconnected("Mouse unplugged. Waiting for it to come back.".into()));
                        break;
                    }
                }
            }
            Err(e) => {
                let text = match e {
                    Error::Io(e) => format!("{e}. Connect the mouse, and close the IGNIX V2 app if it is open."),
                    e => e.to_string(),
                };
                if text != last_error {
                    send(Update::Disconnected(text.clone()));
                    last_error = text;
                }
            }
        }
        match requests.recv_timeout(Duration::from_secs(2)) {
            Err(RecvTimeoutError::Disconnected) => return,
            _ => continue,
        }
    }
}
