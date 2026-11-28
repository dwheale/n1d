//! The N1's vendor HID interface. Any I/O error means the device has gone (unplugged, USB
//! switch, or watchdog reset); callers drop the `Device` and wait for it to reappear.

use anyhow::{bail, Context, Result};
use hidapi::{HidApi, HidDevice};

use crate::protocol::{self, Command, Event, Mode, INPUT_LEN, PID, USAGE_PAGE, VID};

pub struct Device {
    hid: HidDevice,
}

impl Device {
    /// Open the N1 if it's plugged in. `Ok(None)` means it isn't present.
    pub fn open(api: &mut HidApi) -> Result<Option<Device>> {
        api.refresh_devices().context("enumerating HID devices")?;
        let Some(info) = api.device_list().find(|d| {
            d.vendor_id() == VID && d.product_id() == PID && d.usage_page() == USAGE_PAGE
        }) else {
            return Ok(None);
        };
        let hid = info.open_device(api).context("opening the N1")?;
        Ok(Some(Device { hid }))
    }

    fn write(&self, report: &[u8]) -> Result<()> {
        let n = self.hid.write(report).context("writing to the N1")?;
        if n != report.len() {
            bail!("short write to the N1 ({n} of {} bytes)", report.len());
        }
        Ok(())
    }

    pub fn send(&self, cmd: Command) -> Result<()> {
        self.write(&cmd.report())
    }

    /// Put the device in software mode and start a session; input events flow after this.
    pub fn start_session(&self) -> Result<()> {
        self.send(Command::Mode(Mode::Software))?;
        self.send(Command::Dis)?;
        self.send(Command::Connect)
    }

    pub fn set_image(&self, target: u8, jpeg: &[u8]) -> Result<()> {
        for report in protocol::image_reports(target, jpeg) {
            self.write(&report)?;
        }
        Ok(())
    }

    /// Wait up to `timeout_ms` for an input report. `Ok(None)` on timeout or a non-event report.
    pub fn read_event(&self, timeout_ms: i32) -> Result<Option<Event>> {
        let mut buf = [0u8; INPUT_LEN];
        let n = self
            .hid
            .read_timeout(&mut buf, timeout_ms)
            .context("reading from the N1")?;
        Ok(if n == 0 {
            None
        } else {
            protocol::parse_input(&buf[..n])
        })
    }
}
