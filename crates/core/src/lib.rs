pub mod hid;
pub mod monitor;

use std::{fmt, time::Duration};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    Io(String),
    Timeout(&'static str),
    Protocol(String),
    Invalid(String),
    Rejected { report: u8, status: u8 },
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

pub trait Transport {
    fn set_feature(&mut self, report: &[u8]) -> Result<()>;
    fn get_feature(&mut self, report_id: u8) -> Result<Vec<u8>>;
    fn read_event(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>>;
    fn sleep(&mut self, duration: Duration) {
        std::thread::sleep(duration);
    }
}
