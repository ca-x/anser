use std::ops::RangeInclusive;
use std::time::{Duration, Instant};

use blink1rs::{Blink1, Color, DeviceInfo, DeviceKind, Led};
use serde_json::{Map, Value};

use crate::{Device, Error, Serial, claim, device_path, discover};

#[derive(Clone, Copy, Debug)]
enum Effect {
    Blink,
    Breathe,
    Solid,
    Off,
}

/// Validated notification settings shared by both Anser USB adapters.
#[derive(Clone, Debug)]
pub struct Settings {
    serial: Option<Serial>,
    effect: Effect,
    color: Color,
    led: Led,
    repeats: u16,
    step: Duration,
    duration: Option<Duration>,
}

impl Settings {
    /// Reads a blink(1) configuration. Omit `serial` to choose the lowest visible serial.
    ///
    /// # Errors
    ///
    /// Returns [`Error::InvalidConfig`] for unknown fields or invalid values.
    pub fn parse(value: &Value) -> Result<Self, Error> {
        let fields = value.as_object().ok_or(Error::InvalidConfig(
            "blink(1) settings must be a JSON object",
        ))?;
        if fields.keys().any(|field| {
            !matches!(
                field.as_str(),
                "serial"
                    | "effect"
                    | "color"
                    | "brightness"
                    | "repeats"
                    | "step_ms"
                    | "duration_ms"
                    | "led"
            )
        }) {
            return Err(Error::InvalidConfig("unrecognized blink(1) setting"));
        }
        let serial = fields
            .get("serial")
            .map(|value| {
                value
                    .as_str()
                    .and_then(Serial::parse)
                    .ok_or(Error::InvalidConfig(
                        "blink(1) serial must contain eight hexadecimal digits",
                    ))
            })
            .transpose()?;
        let effect = match text(fields, "effect", "blink")? {
            "blink" => Effect::Blink,
            "breathe" => Effect::Breathe,
            "solid" => Effect::Solid,
            "off" => Effect::Off,
            _ => {
                return Err(Error::InvalidConfig(
                    "blink(1) effect must be blink, breathe, solid or off",
                ));
            }
        };
        let led = match text(fields, "led", "all")? {
            "all" => Led::All,
            "1" => Led::N(1),
            "2" => Led::N(2),
            _ => return Err(Error::InvalidConfig("blink(1) LED must be all, 1 or 2")),
        };
        let color = text(fields, "color", "#3399FF")?;
        let color_error = Error::InvalidConfig("blink(1) color must use #RRGGBB");
        if color.len() != 7 || !color.starts_with('#') {
            return Err(color_error);
        }
        let color = color.parse::<Color>().map_err(|_| color_error)?;
        let brightness = integer(
            fields,
            "brightness",
            1..=100,
            "blink(1) brightness must be an integer from 1 to 100",
        )?
        .unwrap_or(60);
        let repeats = integer(
            fields,
            "repeats",
            1..=5,
            "blink(1) repeats must be an integer from 1 to 5",
        )?
        .unwrap_or(2);
        let step_ms = integer(
            fields,
            "step_ms",
            100..=1000,
            "blink(1) step_ms must be an integer from 100 to 1000",
        )?
        .unwrap_or(400);
        let duration = integer(
            fields,
            "duration_ms",
            100..=10_000,
            "blink(1) duration_ms must be an integer from 100 to 10000",
        )?
        .map(|ms| Duration::from_millis(u64::from(ms)));
        // Percentages cover the full 0..255 channel range, including exact full brightness.
        let scale = |c| ((u16::from(c) * brightness + 50) / 100) as u8;
        Ok(Self {
            serial,
            effect,
            color: Color::rgb(scale(color.r), scale(color.g), scale(color.b)),
            led,
            repeats,
            step: Duration::from_millis(u64::from(step_ms)),
            duration,
        })
    }

    /// Plays this effect on local hardware. Call from a blocking worker.
    ///
    /// Blink and breathe end with the targeted LEDs dark. A configured duration sets
    /// their total run time and makes solid turn off on expiry. Without a duration,
    /// solid stays lit until the next command. Off extinguishes the LEDs immediately.
    ///
    /// # Errors
    ///
    /// Returns a device error if the target is unavailable, busy or stops responding.
    /// An individual LED on incompatible hardware returns [`Error::InvalidConfig`].
    pub fn play(&self) -> Result<(), Error> {
        self.play_with(
            discover,
            Blink1::open_serial,
            Instant::now,
            std::thread::sleep,
        )
    }

    pub(super) fn play_with<D: Device>(
        &self,
        mut list: impl FnMut() -> Result<Vec<DeviceInfo>, Error>,
        open: impl FnOnce(&str) -> blink1rs::Result<D>,
        now: impl Fn() -> Instant,
        mut wait: impl FnMut(Duration),
    ) -> Result<(), Error> {
        let before = list()?;
        let serial = self
            .serial
            .or_else(|| before.iter().filter_map(|d| Serial::parse(&d.serial)).min())
            .ok_or(Error::Unavailable)?;
        let name = serial.to_string();
        let path = device_path(&before, &name).ok_or(Error::Unavailable)?;
        let _claim = claim::acquire(serial)?;
        let opened = open(&name);
        // The upstream handle is verified on open. Recheck the listing for ambiguous
        // serials or reassigned paths, including paths lost during a failed open.
        let after = list().map_err(|_| Error::Disconnected)?;
        if device_path(&after, &name) != Some(path) {
            return Err(Error::Disconnected);
        }
        let mut device = opened.map_err(|error| match error {
            blink1rs::Error::NotFound => Error::Disconnected,
            _ => Error::Unavailable,
        })?;
        if self.led != Led::All
            && (!matches!(
                device.kind(),
                DeviceKind::Mk2 | DeviceKind::Mk3 | DeviceKind::Mk4
            ) || device.firmware_version().map_err(|_| Error::Disconnected)? < 204)
        {
            return Err(Error::InvalidConfig(
                "select all LEDs or use blink(1) mk2 or later with firmware 204 or later",
            ));
        }

        // The direct fade opcode also stops active pattern playback on mk1. A zero
        // duration sets the colour immediately and works for both all and single LEDs.
        let mut output = |color, duration| {
            device
                .fade_led(color, duration, self.led)
                .map_err(|_| Error::Disconnected)
        };
        let fade = match self.effect {
            Effect::Off => return output(Color::OFF, Duration::ZERO),
            Effect::Solid => {
                output(self.color, Duration::ZERO)?;
                if let Some(duration) = self.duration {
                    wait(duration);
                    output(Color::OFF, Duration::ZERO)?;
                }
                return Ok(());
            }
            Effect::Blink => Duration::ZERO,
            Effect::Breathe => {
                // A previous solid effect may have left this LED fully lit.
                output(Color::OFF, Duration::ZERO)?;
                self.step
            }
        };
        if let Some(duration) = self.duration {
            let mut boundary = now();
            let end = boundary + duration;
            for color in [self.color, Color::OFF].into_iter().cycle() {
                if boundary >= end {
                    break;
                }
                boundary = (boundary + self.step).min(end);
                let phase = boundary.saturating_duration_since(now());
                if phase.is_zero() {
                    continue;
                }
                output(color, fade.min(phase))?;
                // Account for time spent in USB transfers. Skip expired phases if
                // the host resumes late, and always extinguish a partial final phase.
                let delay = boundary.saturating_duration_since(now());
                if !delay.is_zero() {
                    wait(delay);
                }
            }
            return output(Color::OFF, Duration::ZERO);
        }
        for _ in 0..self.repeats {
            output(self.color, fade)?;
            wait(self.step);
            output(Color::OFF, fade)?;
            wait(self.step);
        }
        Ok(())
    }
}

fn text<'a>(fields: &'a Map<String, Value>, key: &str, default: &'a str) -> Result<&'a str, Error> {
    fields
        .get(key)
        .map_or(Some(default), Value::as_str)
        .ok_or(Error::InvalidConfig(
            "blink(1) effect, LED and color must be strings",
        ))
}

fn integer(
    fields: &Map<String, Value>,
    key: &str,
    range: RangeInclusive<u16>,
    message: &'static str,
) -> Result<Option<u16>, Error> {
    let Some(value) = fields.get(key) else {
        return Ok(None);
    };
    value
        .as_u64()
        .and_then(|n| u16::try_from(n).ok())
        .filter(|n| range.contains(n))
        .map(Some)
        .ok_or(Error::InvalidConfig(message))
}
