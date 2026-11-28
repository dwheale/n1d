//! Byte-level protocol of the VSDinside N1 (USB 5548:1002). See PROTOCOL.md.
//!
//! Everything here is pure: it builds output reports and parses input reports, so it can be
//! tested without a device.

pub const VID: u16 = 0x5548;
pub const PID: u16 = 0x1002;
/// Vendor-defined usage page of the protocol interface (MI_00).
pub const USAGE_PAGE: u16 = 0xFFA0;

/// Output report length, without the leading report-id byte.
pub const REPORT_LEN: usize = 1024;
/// Input report length.
pub const INPUT_LEN: usize = 512;

const PREFIX: &[u8] = b"CRT\0\0";
const ACK: &[u8] = b"ACK\0\0OK\0\0";

/// Key image size in pixels (square).
pub const KEY_SIZE: u32 = 96;
/// Strip slot image size in pixels (square), as VSD Craft sends.
pub const STRIP_SIZE: u32 = 80;

/// Image targets: keys 1-15 are 0x01-0x0f, strip slots 1-3 are 0x10-0x12.
pub fn key_target(key: u8) -> u8 {
    debug_assert!((1..=15).contains(&key));
    key
}

pub fn strip_target(slot: u8) -> u8 {
    debug_assert!((1..=3).contains(&slot));
    0x0f + slot
}

// The enums below describe the whole protocol; the daemon doesn't use every variant.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Keyboard,
    Calculator,
    Software,
}

#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    /// Starts a session; also wakes the screen after `Sleep`.
    Dis,
    /// Starts a session and keeps it alive (send at least every 35 s).
    Connect,
    /// Brightness in percent, 0-100.
    Brightness(u8),
    Mode(Mode),
    /// Clear one image target, or all with `None`.
    Clear(Option<u8>),
    /// Commit: show what was sent since the last commit.
    Commit,
    /// Screen off; `Dis` wakes it.
    Sleep,
}

/// A 1025-byte buffer ready for `hidapi::HidDevice::write`: report id 0, then the report.
fn report(body: &[u8]) -> Vec<u8> {
    debug_assert!(body.len() <= REPORT_LEN);
    let mut out = vec![0u8; REPORT_LEN + 1];
    out[1..=body.len()].copy_from_slice(body);
    out
}

fn crt(name: &[u8], payload: &[u8]) -> Vec<u8> {
    report(&[PREFIX, name, payload].concat())
}

impl Command {
    pub fn report(self) -> Vec<u8> {
        match self {
            Command::Dis => crt(b"DIS", &[]),
            Command::Connect => crt(b"CONNECT", &[]),
            Command::Brightness(pct) => crt(b"LIG", &[0, 0, pct.min(100)]),
            Command::Mode(mode) => {
                let n = match mode {
                    Mode::Keyboard => b'1',
                    Mode::Calculator => b'2',
                    Mode::Software => b'3',
                };
                crt(b"MOD", &[0, 0, n])
            }
            Command::Clear(target) => crt(b"CLE", &[0, 0, 0, target.unwrap_or(0xff)]),
            Command::Commit => crt(b"STP", &[]),
            Command::Sleep => crt(b"HAN", &[]),
        }
    }
}

/// Reports that upload one JPEG to `target` and commit it: `BAT` header, 1024-byte data
/// pages, then `STP`.
pub fn image_reports(target: u8, jpeg: &[u8]) -> Vec<Vec<u8>> {
    assert!(
        jpeg.len() <= u16::MAX as usize,
        "JPEG too large for one upload"
    );
    let len = jpeg.len() as u16;
    let mut out = vec![crt(b"BAT", &[0, 0, (len >> 8) as u8, len as u8, target])];
    out.extend(jpeg.chunks(REPORT_LEN).map(report));
    out.push(Command::Commit.report());
    out
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    /// LCD key 1-15, in reading order.
    Key(u8),
    Extra1,
    Extra2,
    KnobPress,
    KnobLeft,
    KnobRight,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Press(Control),
    Release(Control),
    /// One knob detent; `control` is `KnobLeft` or `KnobRight`.
    Turn(Control),
}

/// Parse a 512-byte input report. Returns `None` for anything that isn't a control event.
pub fn parse_input(buf: &[u8]) -> Option<Event> {
    if buf.len() < 11 || !buf.starts_with(ACK) {
        return None;
    }
    let (id, state) = (buf[9], buf[10]);
    let control = match id {
        0x01..=0x0f => Control::Key(id),
        0x1e => Control::Extra1,
        0x1f => Control::Extra2,
        0x23 => Control::KnobPress,
        0x32 => return Some(Event::Turn(Control::KnobLeft)),
        0x33 => return Some(Event::Turn(Control::KnobRight)),
        _ => return None,
    };
    // State 1 is a press; 0 (and the occasional 2 on extra button 1) is a release.
    Some(if state == 1 {
        Event::Press(control)
    } else {
        Event::Release(control)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_bytes() {
        let r = Command::Brightness(65).report();
        assert_eq!(r.len(), 1025);
        assert_eq!(r[0], 0);
        assert_eq!(&r[1..12], b"CRT\0\0LIG\0\0\x41");
        assert!(r[12..].iter().all(|&b| b == 0));
        assert_eq!(
            &Command::Mode(Mode::Software).report()[1..12],
            b"CRT\0\0MOD\0\x003"
        );
        assert_eq!(
            &Command::Clear(None).report()[1..13],
            b"CRT\0\0CLE\0\0\0\xff"
        );
        assert_eq!(&Command::Connect.report()[1..13], b"CRT\0\0CONNECT");
        assert_eq!(Command::Brightness(200).report()[11], 100);
    }

    #[test]
    fn image_upload_matches_vsd_craft() {
        // VSD Craft: 43 52 54 00 00 42 41 54 00 00 12 77 12 for 4727 bytes to target 0x12.
        let jpeg = vec![0xAB; 0x1277];
        let reports = image_reports(strip_target(3), &jpeg);
        assert_eq!(&reports[0][1..14], b"CRT\0\0BAT\0\0\x12\x77\x12");
        assert_eq!(reports.len(), 1 + 5 + 1); // header, ceil(4727 / 1024) pages, STP
        assert_eq!(&reports[1][1..5], &[0xAB; 4]);
        let last_page = &reports[5];
        assert_eq!(last_page[1 + 4727 % 1024 - 1], 0xAB);
        assert_eq!(last_page[1 + 4727 % 1024], 0);
        assert_eq!(&reports[6][1..9], b"CRT\0\0STP");
    }

    #[test]
    fn parse_events() {
        let mut buf = [0u8; INPUT_LEN];
        buf[..9].copy_from_slice(ACK);
        buf[9] = 0x05;
        buf[10] = 1;
        assert_eq!(parse_input(&buf), Some(Event::Press(Control::Key(5))));
        buf[10] = 0;
        assert_eq!(parse_input(&buf), Some(Event::Release(Control::Key(5))));
        buf[9] = 0x1e;
        buf[10] = 2;
        assert_eq!(parse_input(&buf), Some(Event::Release(Control::Extra1)));
        buf[9] = 0x33;
        buf[10] = 0;
        assert_eq!(parse_input(&buf), Some(Event::Turn(Control::KnobRight)));
        buf[9] = 0xaa;
        buf[10] = 0xff;
        assert_eq!(parse_input(&buf), None);
        assert_eq!(parse_input(&[0u8; INPUT_LEN]), None);
    }
}
