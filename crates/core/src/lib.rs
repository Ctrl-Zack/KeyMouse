//! Types shared by every device driver.

pub mod hid;

use std::{fmt, time::Duration};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// The OS refused the transfer, or the device is gone.
    Io(String),
    Timeout(&'static str),
    /// The device sent something that does not match the known format.
    Protocol(String),
    /// The value is not allowed, so nothing was sent.
    Invalid(String),
    /// The device answered a write with a non-zero status.
    Rejected { report: u8, status: u8 },
    /// The write was accepted, but reading back gave different data.
    Mismatch { report: u8 },
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Io(e) => write!(f, "device communication failed: {e}"),
            Error::Timeout(what) => write!(f, "timed out waiting for {what}"),
            Error::Protocol(e) => write!(f, "unexpected data from device: {e}"),
            Error::Invalid(e) => write!(f, "invalid setting: {e}"),
            Error::Rejected { report, status } => {
                write!(f, "device rejected report {report:#04x} (status {status:#04x})")
            }
            Error::Mismatch { report } => {
                write!(f, "report {report:#04x} did not read back as written")
            }
        }
    }
}

impl std::error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

/// Raw HID access. Buffers always start with the report ID.
pub trait Transport {
    fn set_feature(&mut self, report: &[u8]) -> Result<()>;
    fn get_feature(&mut self, report_id: u8) -> Result<Vec<u8>>;
    /// Next input report from the event interface, or `None` on timeout.
    fn read_event(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;
    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
