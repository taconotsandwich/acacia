use acacia_window::WindowDoubleClickConfig;

use zbus::zvariant::Value;

use crate::event_loop::pointer_conventions::linux::portal::interval;
use crate::event_loop::pointer_conventions::linux::{kdeglobals_double_click, xsettings_double_click};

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
