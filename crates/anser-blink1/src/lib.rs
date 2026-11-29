//! Synchronous blink(1) discovery and playback for the server and desktop client.

use std::fmt;
use std::time::Duration;

use blink1rs::{Blink1, Color, DeviceInfo, DeviceKind, Led};

mod claim;
mod settings;

pub use settings::Settings;

/// Errors safe to return to a notification sender.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Error {
    /// A setting is malformed or incompatible with the selected hardware.
    #[error("{0}")]
    InvalidConfig(&'static str),
    /// No matching accessible device was found, or the HID service could not open it.
    #[error("blink(1) is unavailable. Check the USB connection and device permissions")]
    Unavailable,
    /// Another Anser playback owns the selected device.
    #[error("blink(1) is busy")]
    Busy,
    /// A device seen during discovery disappeared or stopped responding.
    #[error("blink(1) disconnected or stopped responding")]
    Disconnected,
}

impl Error {
    /// Stable error code for channel delivery receipts and desktop notifications.
    pub fn code(&self) -> &'static str {
        match self {
            Self::InvalidConfig(_) => "blink1_invalid_config",
            Self::Unavailable => "blink1_device_unavailable",
            Self::Busy => "blink1_device_busy",
            Self::Disconnected => "blink1_device_disconnected",
        }
    }

    /// Whether a later attempt can succeed with the same settings.
    pub fn retryable(&self) -> bool {
        !matches!(self, Self::InvalidConfig(_))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Serial(u32);

impl Serial {
    fn parse(text: &str) -> Option<Self> {
        if text.len() != 8 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        u32::from_str_radix(text, 16).ok().map(Self)
    }
}

impl fmt::Display for Serial {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:08X}", self.0)
    }
}

/// Lists visible serial numbers in increasing order, as eight uppercase hex digits.
///
/// An empty list means no blink(1) with a readable serial was found.
///
/// # Errors
///
/// Returns [`Error::Unavailable`] when the local HID service cannot enumerate devices.
pub fn devices() -> Result<Vec<String>, Error> {
    let devices = discover()?;
    let serials = ordered_serials(devices.iter().map(|d| d.serial.as_str()));
    Ok(serials.iter().map(ToString::to_string).collect())
}

fn discover() -> Result<Vec<DeviceInfo>, Error> {
    Blink1::list().map_err(|_| Error::Unavailable)
}

fn ordered_serials<'a>(values: impl Iterator<Item = &'a str>) -> Vec<Serial> {
    let mut serials: Vec<_> = values.filter_map(Serial::parse).collect();
    serials.sort_unstable();
    serials.dedup();
    serials
}

fn device_path<'a>(devices: &'a [DeviceInfo], serial: &str) -> Option<&'a str> {
    let mut matches = devices
        .iter()
        .filter(|d| d.serial.eq_ignore_ascii_case(serial));
    let path = matches.next()?.path.as_str();
    if path.is_empty() || matches.any(|d| d.path != path) {
        return None;
    }
    // A stale or ambiguous listing can also assign the same HID path to two serials.
    if devices
        .iter()
        .any(|d| d.path == path && !d.serial.eq_ignore_ascii_case(serial))
    {
        return None;
    }
    Some(path)
}

trait Device {
    fn kind(&self) -> DeviceKind;
    fn firmware_version(&mut self) -> blink1rs::Result<u16>;
    fn fade_led(&mut self, color: Color, duration: Duration, led: Led) -> blink1rs::Result<()>;
}

impl Device for Blink1 {
    fn kind(&self) -> DeviceKind {
        Blink1::kind(self)
    }

    fn firmware_version(&mut self) -> blink1rs::Result<u16> {
        Blink1::firmware_version(self)
    }

    fn fade_led(&mut self, color: Color, duration: Duration, led: Led) -> blink1rs::Result<()> {
        Blink1::fade_led(self, color, duration, led)
    }
}

#[cfg(test)]
mod tests;
