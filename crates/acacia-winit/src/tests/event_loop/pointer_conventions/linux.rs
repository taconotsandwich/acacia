use acacia_window::WindowDoubleClickConfig;

use zbus::names::OwnedErrorName;
use zbus::zvariant::Value;

use crate::event_loop::pointer_conventions::linux::portal::{AfterRead, after_read, interval};
use crate::event_loop::pointer_conventions::linux::{
    kde_double_click, kdeglobals_double_click, xsettings_double_click,
};

/// One XSETTINGS setting in `big_endian` order, as a manager writes it.
fn setting(big_endian: bool, kind: u8, name: &str, value: &[u8]) -> Vec<u8> {
    let card16 = |value: u16| {
        if big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    };
    let mut bytes = vec![kind, 0];
    bytes.extend(card16(name.len() as u16));
    bytes.extend(name.as_bytes());
    bytes.resize(bytes.len().next_multiple_of(4), 0);
    bytes.extend([7, 7, 7, 7]);
    bytes.extend(value);
    bytes
}

fn card32(big_endian: bool, value: u32) -> [u8; 4] {
    if big_endian {
        value.to_be_bytes()
    } else {
        value.to_le_bytes()
    }
}

fn property(big_endian: bool, settings: &[Vec<u8>]) -> Vec<u8> {
    let mut bytes = vec![u8::from(big_endian), 0, 0, 0];
    bytes.extend(card32(big_endian, 42));
    bytes.extend(card32(big_endian, settings.len() as u32));
    for setting in settings {
        bytes.extend(setting);
    }
    bytes
}

fn integer(big_endian: bool, name: &str, value: i32) -> Vec<u8> {
    setting(big_endian, 0, name, &card32(big_endian, value as u32))
}

#[test]
fn xsettings_state_the_interval_and_drift_past_strings_and_colours() {
    for big_endian in [false, true] {
        let mut theme = card32(big_endian, 7).to_vec();
        theme.extend(b"Adwaita\0");
        let settings = [
            setting(big_endian, 1, "Net/ThemeName", &theme),
            setting(big_endian, 2, "Gtk/Colour", &[1, 2, 3, 4, 5, 6, 7, 8]),
            integer(big_endian, "Net/DoubleClickTime", 400),
            integer(big_endian, "Net/DoubleClickDistance", 8),
            integer(big_endian, "Net/DndDragThreshold", 9),
        ];
        assert_eq!(
            xsettings_double_click(&property(big_endian, &settings)),
            Some(WindowDoubleClickConfig {
                interval_secs: 0.4,
                slop_logical: 8.0,
            }),
            "big endian: {big_endian}"
        );
    }
}

#[test]
fn xsettings_that_state_one_limit_keep_the_common_other() {
    let default = WindowDoubleClickConfig::default();
    let time = property(false, &[integer(false, "Net/DoubleClickTime", 250)]);
    assert_eq!(
        xsettings_double_click(&time),
        Some(WindowDoubleClickConfig {
            interval_secs: 0.25,
            ..default
        })
    );
    let distance = property(false, &[integer(false, "Net/DoubleClickDistance", 0)]);
    assert_eq!(
        xsettings_double_click(&distance),
        Some(WindowDoubleClickConfig {
            slop_logical: 0.0,
            ..default
        })
    );
    // A time that is no time keeps the common interval.
    let zero = property(false, &[integer(false, "Net/DoubleClickTime", 0)]);
    assert_eq!(xsettings_double_click(&zero), Some(default));
}

#[test]
fn xsettings_without_the_limits_or_out_of_shape_state_nothing() {
    let other = property(false, &[integer(false, "Net/CursorBlinkTime", 1200)]);
    assert_eq!(xsettings_double_click(&other), None);
    assert_eq!(xsettings_double_click(&[]), None);

    let mut unknown_order = property(false, &[integer(false, "Net/DoubleClickTime", 400)]);
    unknown_order[0] = 2;
    assert_eq!(xsettings_double_click(&unknown_order), None);

    let whole = property(false, &[integer(false, "Net/DoubleClickTime", 400)]);
    for cut in 1..whole.len() {
        assert_eq!(xsettings_double_click(&whole[..cut]), None, "cut at {cut}");
    }

    let unknown_kind = property(
        false,
        &[
            setting(false, 3, "Net/Other", &[0; 4]),
            integer(false, "Net/DoubleClickTime", 400),
        ],
    );
    assert_eq!(xsettings_double_click(&unknown_kind), None);

    // A string whose length runs past the property ends the read.
    let mut runaway = card32(false, u32::MAX).to_vec();
    runaway.extend([0; 4]);
    let past = property(
        false,
        &[
            setting(false, 1, "Net/ThemeName", &runaway),
            integer(false, "Net/DoubleClickTime", 400),
        ],
    );
    assert_eq!(xsettings_double_click(&past), None);
}

#[test]
fn kdeglobals_states_the_interval_in_its_kde_group() {
    let text = "[General]\nDoubleClickInterval=100\n\n[KDE]\nSingleClick=false\n DoubleClickInterval = 650 \n";
    assert_eq!(
        kdeglobals_double_click(text),
        Some(WindowDoubleClickConfig {
            interval_secs: 0.65,
            ..WindowDoubleClickConfig::default()
        })
    );
    assert_eq!(kdeglobals_double_click("[General]\nDoubleClickInterval=100\n"), None);
    assert_eq!(kdeglobals_double_click("[KDE]\nDoubleClickInterval=0\n"), None);
    assert_eq!(kdeglobals_double_click("[KDE]\nDoubleClickInterval=soon\n"), None);
    assert_eq!(kdeglobals_double_click("[KDE][Other]\nDoubleClickInterval=400\n"), None);
}

#[test]
fn the_portal_states_the_interval_as_milliseconds_in_an_int32() {
    assert_eq!(interval(&Value::I32(400)), Some(0.4));
    for value in [Value::I32(0), Value::I32(-1), Value::U32(400), Value::from("400")] {
        assert_eq!(interval(&value), None, "{value:?}");
    }
}

/// The error a portal answers `ReadOne` with when it names the error `name`.
fn method_error(name: &str) -> zbus::Error {
    let call = zbus::Message::method_call("/org/freedesktop/portal/desktop", "ReadOne")
        .and_then(|builder| builder.build(&()))
        .expect("method call");
    zbus::Error::MethodError(OwnedErrorName::try_from(name).expect("error name"), None, call)
}

#[test]
fn the_thread_follows_only_a_setting_the_portal_holds() {
    let held = |value: Value<'_>| Ok(value.try_into_owned().expect("owned value"));
    assert_eq!(after_read(&held(Value::I32(400))), AfterRead::Follow(Some(0.4)));
    // The setting exists but states no interval yet; a change may.
    assert_eq!(after_read(&held(Value::U32(400))), AfterRead::Follow(None));

    // KDE's portal on Wayland, or any without the GNOME schema; a portal
    // older than ReadOne; no portal on the bus.
    for missing in [
        method_error("org.freedesktop.portal.Error.NotFound"),
        method_error("org.freedesktop.DBus.Error.UnknownMethod"),
        zbus::Error::FDO(Box::new(zbus::fdo::Error::ServiceUnknown(
            "org.freedesktop.portal.Desktop".to_string(),
        ))),
    ] {
        assert_eq!(after_read(&Err(missing)), AfterRead::End);
    }
}

const KDE_CHILD_EXPECT: &str = "ACACIA_TEST_KDE_DOUBLE_CLICK_EXPECT";

struct TempConfigDir(std::path::PathBuf);

impl Drop for TempConfigDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn kde_double_click_reads_kdeglobals_from_environment() {
    if let Ok(expected) = std::env::var(KDE_CHILD_EXPECT) {
        let actual = kde_double_click();
        if expected == "none" {
            assert_eq!(actual, None);
        } else {
            let millis: u32 = expected.parse().expect("expected millis");
            assert_eq!(
                actual,
                Some(WindowDoubleClickConfig {
                    interval_secs: f64::from(millis) / 1000.0,
                    ..WindowDoubleClickConfig::default()
                })
            );
        }
        return;
    }

    let unique = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("system clock")
        .as_nanos();
    let root = TempConfigDir(std::env::temp_dir().join(format!("acacia-kde-dc-{}-{unique}", std::process::id())));
    let xdg_dir = root.0.join("xdg");
    let home_dir = root.0.join("home");
    std::fs::create_dir_all(&xdg_dir).expect("create XDG config dir");
    std::fs::create_dir_all(home_dir.join(".config")).expect("create HOME .config dir");
    std::fs::write(xdg_dir.join("kdeglobals"), "[KDE]\nDoubleClickInterval=650\n").expect("write XDG kdeglobals");
    std::fs::write(home_dir.join(".config/kdeglobals"), "[KDE]\nDoubleClickInterval=325\n")
        .expect("write HOME kdeglobals");

    let exe = std::env::current_exe().expect("test executable");
    let module = module_path!().split_once("::").map_or(module_path!(), |(_, rest)| rest);
    let filter = format!("{module}::kde_double_click_reads_kdeglobals_from_environment");

    let run_case = |desktop: &str, xdg: Option<&std::path::Path>, home: Option<&std::path::Path>, expect: &str| {
        let mut command = std::process::Command::new(&exe);
        command
            .args(["--exact", &filter])
            .env(KDE_CHILD_EXPECT, expect)
            .env("XDG_CURRENT_DESKTOP", desktop);
        match xdg {
            Some(dir) => {
                command.env("XDG_CONFIG_HOME", dir);
            }
            None => {
                command.env_remove("XDG_CONFIG_HOME");
            }
        }
        match home {
            Some(dir) => {
                command.env("HOME", dir);
            }
            None => {
                command.env_remove("HOME");
            }
        }
        let output = command.output().expect("run kde_double_click child test");
        assert!(
            output.status.success(),
            "kde_double_click child case ({desktop}, expect={expect}) failed:\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    };

    run_case("GNOME:KDE", Some(&xdg_dir), None, "650");
    run_case("KDE", Some(std::path::Path::new("")), Some(&home_dir), "325");
    run_case("GNOME", Some(&xdg_dir), None, "none");
}
