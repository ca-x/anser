use std::cell::{Cell, RefCell};
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use serde_json::{Value, json};

use super::*;

#[derive(Debug, PartialEq, Eq)]
enum Call {
    Open(String),
    Firmware,
    Fade(Color, Duration, Led),
    Wait(Duration),
}

struct Mock {
    available: Vec<Serial>,
    calls: RefCell<Vec<Call>>,
    kind: DeviceKind,
    version: u16,
    writes: Cell<usize>,
    disconnect_at: Option<usize>,
}

pub(super) fn test_serial() -> Serial {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    Serial((std::process::id() << 8) | NEXT.fetch_add(1, Ordering::Relaxed))
}

fn listed(serial: Serial, path: &str) -> DeviceInfo {
    DeviceInfo {
        serial: serial.to_string(),
        path: path.to_owned(),
        kind: DeviceKind::Mk2,
    }
}

fn snapshot(serials: &[Serial]) -> Vec<DeviceInfo> {
    serials
        .iter()
        .map(|s| listed(*s, &format!("mock-{s}")))
        .collect()
}

impl Mock {
    fn new() -> Self {
        Self {
            available: vec![test_serial()],
            calls: RefCell::default(),
            kind: DeviceKind::Mk2,
            version: 204,
            writes: Cell::default(),
            disconnect_at: None,
        }
    }

    fn play(&self, config: Value) -> Result<(), Error> {
        let clock = Cell::new(Instant::now());
        Settings::parse(&config)?.play_with(
            || Ok(snapshot(&self.available)),
            |s| {
                self.calls.borrow_mut().push(Call::Open(s.to_owned()));
                Ok(self)
            },
            || clock.get(),
            |d| {
                self.calls.borrow_mut().push(Call::Wait(d));
                clock.set(clock.get() + d);
            },
        )
    }
}

impl Device for &Mock {
    fn kind(&self) -> DeviceKind {
        self.kind
    }

    fn firmware_version(&mut self) -> blink1rs::Result<u16> {
        self.calls.borrow_mut().push(Call::Firmware);
        Ok(self.version)
    }

    fn fade_led(&mut self, color: Color, duration: Duration, led: Led) -> blink1rs::Result<()> {
        self.calls
            .borrow_mut()
            .push(Call::Fade(color, duration, led));
        let n = self.writes.get() + 1;
        self.writes.set(n);
        if self.disconnect_at == Some(n) {
            return Err(blink1rs::Error::BadResponse);
        }
        Ok(())
    }
}

#[test]
fn discovery_returns_canonical_sorted_unique_serials() {
    let values = [
        "4DE00000",
        "2ef00a05",
        "not/usb!",
        "1234567",
        "+ABCDEF1",
        "2EF00A05",
        "20b00AB2",
        " 20000000",
    ];
    let serials = ordered_serials(values.into_iter());
    assert_eq!(
        serials.iter().map(ToString::to_string).collect::<Vec<_>>(),
        ["20B00AB2", "2EF00A05", "4DE00000"]
    );
}

#[test]
fn strict_validation_rejects_malformed_fields_and_bounds() {
    let invalid = [
        json!(null),
        json!([]),
        json!({"test_mode":true}),
        json!({"serial":null}),
        json!({"serial":""}),
        json!({"serial":12345678}),
        json!({"serial":" USB12345"}),
        json!({"serial":"+ABCDEF1"}),
        json!({"serial":"../hid0"}),
        json!({"effect":"Flash"}),
        json!({"led":1}),
        json!({"led":"3"}),
        json!({"color":null}),
        json!({"color":"3399ff"}),
        json!({"color":"#1122ZZ"}),
        json!({"color":"#123"}),
        json!({"color":"#１２３"}),
        json!({"brightness":0}),
        json!({"brightness":101}),
        json!({"brightness":1.5}),
        json!({"brightness":"60"}),
        json!({"repeats":0}),
        json!({"repeats":6}),
        json!({"step_ms":99}),
        json!({"step_ms":1001}),
        json!({"step_ms":-1}),
        json!({"step_ms":u64::MAX}),
        json!({"duration_ms":99}),
        json!({"duration_ms":10001}),
        json!({"duration_ms":null}),
        json!({"duration_ms":"400"}),
        json!({"duration_ms":800.5}),
    ];
    for input in invalid {
        let e = Settings::parse(&input).expect_err("must reject invalid configuration");
        assert_eq!(e.code(), "blink1_invalid_config", "{input}");
        assert!(!e.retryable(), "{input}");
        assert!(!e.to_string().contains("../hid0"));
    }
}

#[test]
fn default_blink_sends_two_bounded_pulses_at_sixty_percent() {
    let mock = Mock::new();
    mock.play(json!({})).unwrap();
    let step = Duration::from_millis(400);
    let color = Color::rgb(31, 92, 153);
    let mut expected = vec![Call::Open(mock.available[0].to_string())];
    for _ in 0..2 {
        expected.extend([
            Call::Fade(color, Duration::ZERO, Led::All),
            Call::Wait(step),
            Call::Fade(Color::OFF, Duration::ZERO, Led::All),
            Call::Wait(step),
        ]);
    }
    assert_eq!(mock.calls.into_inner(), expected);
}

#[test]
fn breathe_starts_dark_and_completes_both_fades_on_the_selected_led() {
    let mock = Mock::new();
    mock.play(
        json!({"color":"#ff8001","effect":"breathe","brightness":100,
        "led":"2","repeats":1,"step_ms":100}),
    )
    .unwrap();
    let step = Duration::from_millis(100);
    assert_eq!(
        mock.calls.into_inner(),
        [
            Call::Open(mock.available[0].to_string()),
            Call::Firmware,
            Call::Fade(Color::OFF, Duration::ZERO, Led::N(2)),
            Call::Fade(Color::rgb(255, 128, 1), step, Led::N(2)),
            Call::Wait(step),
            Call::Fade(Color::OFF, step, Led::N(2)),
            Call::Wait(step),
        ]
    );
}

#[test]
fn maximum_effect_sleeps_ten_seconds_in_total() {
    let mock = Mock::new();
    mock.play(json!({"repeats":5,"step_ms":1000})).unwrap();
    assert_eq!(mock.writes.get(), 10);
    let total: Duration = mock
        .calls
        .borrow()
        .iter()
        .filter_map(|call| {
            if let Call::Wait(d) = call {
                Some(*d)
            } else {
                None
            }
        })
        .sum();
    assert_eq!(total, Duration::from_secs(10));
}

#[test]
fn solid_and_manual_off_each_send_one_immediate_command() {
    for (effect, result) in [("solid", Color::rgb(3, 0, 0)), ("off", Color::OFF)] {
        let mock = Mock::new();
        mock.play(json!({"effect":effect, "color":"#ff0000", "brightness":1, "led":"1"}))
            .unwrap();
        assert_eq!(
            mock.calls.into_inner(),
            [
                Call::Open(mock.available[0].to_string()),
                Call::Firmware,
                Call::Fade(result, Duration::ZERO, Led::N(1)),
            ]
        );
    }
}

#[test]
fn timed_blink_uses_the_step_rhythm_past_repeats_and_truncates_the_final_pulse() {
    let mock = Mock::new();
    mock.play(
        json!({"effect":"blink","duration_ms":250,"repeats":1,"step_ms":100,
                     "color":"#FF0000", "brightness":100}),
    )
    .unwrap();
    let step = Duration::from_millis(100);
    assert_eq!(
        mock.calls.take(),
        [
            Call::Open(mock.available[0].to_string()),
            Call::Fade(Color::RED, Duration::ZERO, Led::All),
            Call::Wait(step),
            Call::Fade(Color::OFF, Duration::ZERO, Led::All),
            Call::Wait(step),
            Call::Fade(Color::RED, Duration::ZERO, Led::All),
            Call::Wait(Duration::from_millis(50)),
            Call::Fade(Color::OFF, Duration::ZERO, Led::All),
        ]
    );
}

#[test]
fn timed_breathe_bounds_both_partial_fades_and_finishes_dark() {
    let step = Duration::from_millis(400);
    for total in [100, 450] {
        let mock = Mock::new();
        mock.play(
            json!({"effect":"breathe", "duration_ms":total, "step_ms":400,
                         "color":"#0000FF", "brightness":100, "led":"1"}),
        )
        .unwrap();
        let rise = step.min(Duration::from_millis(total));
        let mut expected = vec![
            Call::Open(mock.available[0].to_string()),
            Call::Firmware,
            Call::Fade(Color::OFF, Duration::ZERO, Led::N(1)),
            Call::Fade(Color::BLUE, rise, Led::N(1)),
            Call::Wait(rise),
        ];
        if total == 450 {
            let fall = Duration::from_millis(50);
            expected.extend([Call::Fade(Color::OFF, fall, Led::N(1)), Call::Wait(fall)]);
        }
        expected.push(Call::Fade(Color::OFF, Duration::ZERO, Led::N(1)));
        assert_eq!(mock.calls.take(), expected);
    }
}

#[test]
fn timed_solid_holds_for_the_full_duration_and_manual_off_does_not_wait() {
    let mock = Mock::new();
    let serial = mock.available[0].to_string();
    mock.play(json!({"effect":"solid","duration_ms":10000,"color":"#00FF00","brightness":100}))
        .unwrap();
    assert_eq!(
        mock.calls.take(),
        [
            Call::Open(serial.clone()),
            Call::Fade(Color::GREEN, Duration::ZERO, Led::All),
            Call::Wait(Duration::from_secs(10)),
            Call::Fade(Color::OFF, Duration::ZERO, Led::All),
        ]
    );
    mock.play(json!({"effect":"off","duration_ms":10000}))
        .unwrap();
    assert_eq!(
        mock.calls.take(),
        [
            Call::Open(serial),
            Call::Fade(Color::OFF, Duration::ZERO, Led::All)
        ]
    );
}

#[test]
fn timed_effect_skips_expired_phases_after_a_late_wakeup() {
    let mock = Mock::new();
    let clock = Cell::new(Instant::now());
    let mut first = true;
    let settings = Settings::parse(&json!({"effect":"breathe","duration_ms":500,"step_ms":100,
        "color":"#FF0000","brightness":100}))
    .unwrap();
    settings
        .play_with(
            || Ok(snapshot(&mock.available)),
            |_| Ok(&mock),
            || clock.get(),
            |delay| {
                mock.calls.borrow_mut().push(Call::Wait(delay));
                let oversleep = if first {
                    Duration::from_millis(360)
                } else {
                    Duration::ZERO
                };
                first = false;
                clock.set(clock.get() + delay + oversleep);
            },
        )
        .unwrap();
    let step = Duration::from_millis(100);
    let remainder = Duration::from_millis(40);
    assert_eq!(
        mock.calls.take(),
        [
            Call::Fade(Color::OFF, Duration::ZERO, Led::All),
            Call::Fade(Color::RED, step, Led::All),
            Call::Wait(step),
            Call::Fade(Color::RED, remainder, Led::All),
            Call::Wait(remainder),
            Call::Fade(Color::OFF, Duration::ZERO, Led::All),
        ]
    );
}

#[test]
fn single_led_requires_a_supported_generation_and_firmware_before_any_colour_write() {
    for (kind, version) in [
        (DeviceKind::Mk1, 101),
        (DeviceKind::Unknown, 306),
        (DeviceKind::Mk2, 203),
    ] {
        let mut mock = Mock::new();
        mock.kind = kind;
        mock.version = version;
        let err = mock.play(json!({"effect":"off","led":"2"})).unwrap_err();
        assert_eq!(err.code(), "blink1_invalid_config");
        assert_eq!(mock.writes.get(), 0);
        mock.play(json!({"effect":"off","led":"all"})).unwrap();
        assert_eq!(mock.writes.get(), 1);
    }
}

#[test]
fn automatic_and_explicit_selection_open_only_the_chosen_serial() {
    let mut mock = Mock::new();
    let first = Serial(mock.available[0].0 & 0x00FF_FFFF);
    let second = Serial(first.0 | 0xA000_0000);
    mock.available = vec![first, second];
    mock.play(json!({"effect":"off"})).unwrap();
    mock.play(json!({"effect":"off","serial":second.to_string().to_lowercase()}))
        .unwrap();
    let calls = mock.calls.take();
    assert_eq!(calls[0], Call::Open(first.to_string()));
    assert_eq!(calls[2], Call::Open(second.to_string()));
    let missing = Serial(second.0 + 1);
    assert_eq!(
        mock.play(json!({"serial":missing.to_string()})),
        Err(Error::Unavailable)
    );
    mock.available.clear();
    assert_eq!(mock.play(json!({})), Err(Error::Unavailable));
    assert!(mock.calls.borrow().is_empty());
}

#[test]
fn losing_a_listed_device_during_open_does_not_redirect_to_a_second_device() {
    let first = test_serial();
    let second = test_serial();
    let result = Settings::parse(&json!({})).unwrap().play_with(
        || Ok(snapshot(&[first, second])),
        |s| {
            assert_eq!(s, first.to_string());
            Err::<&Mock, _>(blink1rs::Error::NotFound)
        },
        Instant::now,
        |_| panic!("disconnected device must not start an effect"),
    );
    assert_eq!(result, Err(Error::Disconnected));
}

#[test]
fn open_failures_are_retryable_and_do_not_expose_usb_details() {
    let selected = test_serial();
    let result = Settings::parse(&json!({})).unwrap().play_with(
        || Ok(snapshot(&[selected])),
        |_| {
            let denied = std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "/dev/private-usb-path",
            );
            Err::<&Mock, _>(blink1rs::Error::Hid(denied.into()))
        },
        Instant::now,
        |_| panic!("failed open must not start an effect"),
    );
    let err = result.unwrap_err();
    assert_eq!(err.code(), "blink1_device_unavailable");
    assert!(err.retryable());
    assert!(!err.to_string().contains("private-usb-path"));
}

#[test]
fn hotplug_checks_the_serial_and_path_after_open_before_sending_any_command() {
    let mock = Mock::new();
    let target = mock.available[0];
    let other = test_serial();
    let settings = Settings::parse(&json!({"serial":target.to_string(), "led":"2"})).unwrap();
    for after in [
        vec![],
        vec![listed(other, "hid-a")],
        vec![listed(target, "hid-b"), listed(other, "hid-a")],
        vec![listed(target, "hid-a"), listed(target, "hid-b")],
        vec![listed(target, "hid-a"), listed(other, "hid-a")],
    ] {
        let connected = RefCell::new(vec![listed(target, "hid-a")]);
        let opened = Cell::new(false);
        let result = settings.play_with(
            || Ok(connected.borrow().clone()),
            |_| {
                opened.set(true);
                connected.replace(after);
                Ok(&mock)
            },
            Instant::now,
            |_| panic!("mismatched identity must not start an effect"),
        );
        assert!(opened.get());
        assert_eq!(result, Err(Error::Disconnected));
        assert!(mock.calls.borrow().is_empty());
    }
}

#[test]
fn hotplug_classifies_a_failed_open_against_the_fresh_listing() {
    let selected = test_serial();
    let mut scans = [snapshot(&[selected]), vec![]].into_iter();
    let result = Settings::parse(&json!({})).unwrap().play_with(
        || Ok(scans.next().unwrap()),
        |_| {
            Err::<&Mock, _>(blink1rs::Error::Hid(
                std::io::Error::other("USB open failed").into(),
            ))
        },
        Instant::now,
        |_| panic!("a disappeared device must not start an effect"),
    );
    assert_eq!(result, Err(Error::Disconnected));
}

#[test]
fn an_unrelated_hotplug_does_not_interrupt_the_chosen_path() {
    let mock = Mock::new();
    let target = mock.available[0];
    let other = test_serial();
    let mut scans = [
        vec![listed(target, "hid-a"), listed(other, "hid-b")],
        vec![listed(other, "hid-c"), listed(target, "hid-a")],
    ]
    .into_iter();
    Settings::parse(&json!({"effect":"off","serial":target.to_string()}))
        .unwrap()
        .play_with(
            || Ok(scans.next().unwrap()),
            |_| Ok(&mock),
            Instant::now,
            |_| panic!("off must use a single immediate command"),
        )
        .unwrap();
    assert_eq!(
        mock.calls.take(),
        [Call::Fade(Color::OFF, Duration::ZERO, Led::All)]
    );
}

#[test]
fn output_error_stops_immediately_and_releases_the_device() {
    let mut mock = Mock::new();
    mock.disconnect_at = Some(2);
    let err = mock.play(json!({"repeats":5})).unwrap_err();
    assert_eq!(err.code(), "blink1_device_disconnected");
    assert!(err.retryable());
    assert_eq!(mock.writes.get(), 2);
    assert_eq!(mock.calls.borrow().len(), 4);
    mock.play(json!({"effect":"off"})).unwrap();
}

#[test]
fn an_occupied_device_returns_busy_without_redirecting_or_queuing() {
    let mut mock = Mock::new();
    let first = mock.available[0];
    let second = test_serial();
    mock.available.push(second);
    let guard = claim::acquire(first).unwrap();
    let err = mock.play(json!({})).unwrap_err();
    assert_eq!(err.code(), "blink1_device_busy");
    assert!(err.retryable());
    assert!(mock.calls.borrow().is_empty());
    mock.play(json!({"serial":second.to_string(),"effect":"off"}))
        .unwrap();
    drop(guard);
    mock.play(json!({"effect":"off"})).unwrap();
}

#[test]
fn usb_claim_coordinates_separate_anser_processes() {
    const PROBE: &str = "ANSER_BLINK1_TEST_CLAIM";
    const BUSY: &str = "ANSER_BLINK1_TEST_EXPECT_BUSY";
    if let Ok(serial) = std::env::var(PROBE) {
        let claim = claim::acquire(Serial::parse(&serial).unwrap());
        if std::env::var_os(BUSY).is_some() {
            assert_eq!(claim.unwrap_err(), Error::Busy);
        } else {
            claim.unwrap();
        }
        return;
    }
    let serial = test_serial();
    let mut probe = Command::new(std::env::current_exe().unwrap());
    probe
        .args([
            "--exact",
            "tests::usb_claim_coordinates_separate_anser_processes",
        ])
        .env(PROBE, serial.to_string());
    let guard = claim::acquire(serial).unwrap();
    assert!(probe.env(BUSY, "1").status().unwrap().success());
    drop(guard);
    assert!(probe.env_remove(BUSY).status().unwrap().success());
}

#[cfg(windows)]
#[test]
fn windows_claim_recognizes_an_existing_mutex_with_a_restrictive_acl() {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::Security::{
        ACL, ACL_REVISION, DACL_SECURITY_INFORMATION, SE_DACL_PRESENT, SECURITY_DESCRIPTOR,
        SetKernelObjectSecurity,
    };
    use windows_sys::Win32::System::Threading::CreateMutexW;

    // An empty DACL denies access to the mutex state, as can the default DACL of
    // a Windows service account when a desktop process looks for the same object.
    let mut acl = ACL {
        AclRevision: ACL_REVISION as u8,
        AclSize: size_of::<ACL>() as u16,
        ..Default::default()
    };
    let mut descriptor = SECURITY_DESCRIPTOR {
        Revision: 1,
        Control: SE_DACL_PRESENT,
        Dacl: &raw mut acl,
        ..Default::default()
    };
    let serial = test_serial();
    let name: Vec<u16> = format!("Global\\AnserBlink1-{serial}\0")
        .encode_utf16()
        .collect();
    // SAFETY: the name is a live NUL-terminated string and a null descriptor
    // selects default security for the initial handle.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    assert!(!handle.is_null(), "{}", std::io::Error::last_os_error());
    // SAFETY: this call owns the valid handle returned by CreateMutexW.
    let owner = unsafe { OwnedHandle::from_raw_handle(handle) };
    // SAFETY: owner keeps handle open, and descriptor refers to a live empty ACL.
    let changed = unsafe {
        SetKernelObjectSecurity(
            handle,
            DACL_SECURITY_INFORMATION,
            (&raw mut descriptor).cast(),
        )
    };
    assert_ne!(changed, 0, "{}", std::io::Error::last_os_error());
    assert_eq!(claim::acquire(serial).unwrap_err(), Error::Busy);
    drop(owner);
    claim::acquire(serial).unwrap();
}
