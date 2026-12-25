//! `Transport` over real HID devices.

use crate::{Error, Result, Transport};
use hidapi::{HidApi, HidDevice};
use std::time::Duration;

/// Identifies one HID interface. Usage is checked as well as the USB ID,
/// because budget devices often share IDs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Match {
    pub vid: u16,
    pub pid: u16,
    pub usage_page: u16,
    pub usage: u16,
}

pub struct Hid {
    config: HidDevice,
    events: HidDevice,
}

fn io(e: hidapi::HidError) -> Error {
    Error::Io(e.to_string())
}

pub fn api() -> Result<HidApi> {
    HidApi::new().map_err(io)
}

pub fn is_present(api: &HidApi, m: Match) -> bool {
    find(api, m).is_some()
}

fn find(api: &HidApi, m: Match) -> Option<&hidapi::DeviceInfo> {
    api.device_list().find(|d| {
        (d.vendor_id(), d.product_id(), d.usage_page(), d.usage())
            == (m.vid, m.pid, m.usage_page, m.usage)
    })
}

impl Hid {
    pub fn open(api: &HidApi, config: Match, events: Match) -> Result<Self> {
        let open = |m| {
            let info = find(api, m).ok_or_else(|| Error::Io("device not connected".into()))?;
            info.open_device(api).map_err(io)
        };
        Ok(Hid { config: open(config)?, events: open(events)? })
    }
}

impl Transport for Hid {
    fn set_feature(&mut self, report: &[u8]) -> Result<()> {
        let mut buf = [0u8; 64];
        buf.get_mut(..report.len())
            .ok_or_else(|| Error::Invalid("report too long".into()))?
            .copy_from_slice(report);
        self.config.send_feature_report(&buf).map_err(io)
    }

    fn get_feature(&mut self, report_id: u8) -> Result<Vec<u8>> {
        let mut buf = vec![0u8; 64];
        buf[0] = report_id;
        self.config.get_feature_report(&mut buf).map_err(io)?;
        Ok(buf)
    }

    fn read_event(&mut self, timeout: Duration) -> Result<Option<Vec<u8>>> {
        let mut buf = [0u8; 64];
        let n = self.events.read_timeout(&mut buf, timeout.as_millis() as i32).map_err(io)?;
        Ok((n > 0).then(|| buf[..n].to_vec()))
    }
}
