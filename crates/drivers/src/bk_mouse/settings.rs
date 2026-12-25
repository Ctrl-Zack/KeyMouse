use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    pub dpi: Dpi,
    pub light: Light,
    pub rate_hz: u16,
    pub buttons: [Action; 5],
}

impl<T: Transport> Mouse<T> {
    pub fn read_settings(&mut self) -> Result<Settings> {
        let profile = self.active_profile()?;
        let buttons = self.read(BUTTONS, profile)?;
        Ok(Settings {
            dpi: Dpi::decode(&self.read(DPI, profile)?)?,
            light: Light::decode(&self.read(LIGHT, profile)?)?,
            rate_hz: decode_rate(&self.read(RATE, profile)?)?,
            buttons: std::array::from_fn(|slot| action(&buttons, slot)),
        })
    }

    pub fn write_settings(&mut self, new: &Settings) -> Result<Settings> {
        let profile = self.active_profile()?;
        let mut pending = Vec::new();
        for report in [RATE, DPI, LIGHT, BUTTONS] {
            let old = self.read(report, profile)?;
            let mut block = old.clone();
            match report.id {
                0x04 => new.dpi.encode(&mut block)?,
                0x05 => new.light.encode(&mut block)?,
                0x06 => encode_rate(new.rate_hz, &mut block)?,
                _ => {
                    for (slot, &a) in new.buttons.iter().enumerate() {
                        if action(&old, slot) != a {
                            set_action(&mut block, slot, a)?;
                        }
                    }
                    if !new.buttons.contains(&Action::LEFT_CLICK) {
                        return Err(Error::Invalid("one button must stay left click".into()));
                    }
                }
            }
            if block.bytes()[3..] != old.bytes()[3..] {
                pending.push((report, block));
            }
        }
        for (report, block) in pending {
            self.write(report, profile, block)?;
        }
        self.read_settings()
    }
}
