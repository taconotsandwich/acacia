//! A Linux desktop's double-click limits: the XSETTINGS an X11 desktop
//! serves, KDE's own `kdeglobals`, and the interval GNOME's settings portal
//! reports.

use std::path::PathBuf;

use acacia_window::WindowDoubleClickConfig;

pub(in crate::event_loop) mod portal;

/// KDE's double-click interval, when the session is KDE's and its user
/// file states one. KDE keeps no drift limit, so the common one stands.
pub(in crate::event_loop) fn kde_double_click() -> Option<WindowDoubleClickConfig> {
    let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok()?;
    if !desktop.split(':').any(|name| name == "KDE") {
        return None;
    }
    let config = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))?;
    kdeglobals_double_click(&std::fs::read_to_string(config.join("kdeglobals")).ok()?)
}

/// `DoubleClickInterval`, in milliseconds, from the `[KDE]` group of a
/// `kdeglobals` file.
pub(in crate::event_loop) fn kdeglobals_double_click(text: &str) -> Option<WindowDoubleClickConfig> {
    let mut in_kde = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_kde = line == "[KDE]";
        } else if in_kde
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "DoubleClickInterval"
        {
            let millis = value.trim().parse::<u32>().ok().filter(|millis| *millis > 0)?;
            return Some(WindowDoubleClickConfig {
                interval_secs: f64::from(millis) / 1000.0,
                ..WindowDoubleClickConfig::default()
            });
        }
    }
    None
}

/// `Net/DoubleClickTime`, in milliseconds, and `Net/DoubleClickDistance`, in
/// pixels, from an `_XSETTINGS_SETTINGS` property, the common default
/// standing for the one it lacks. None when it states neither or does not
/// parse.
///
/// The property is a byte-order byte, three unused bytes, the serial and the
/// setting count, then each setting: its type, an unused byte, the name's
/// length, the name padded to four bytes, its last-change serial, and the
/// value: an `INT32`, a length and string padded to four bytes, or four
/// `CARD16` colour channels.
#[cfg(any(feature = "x11", test))]
pub(in crate::event_loop) fn xsettings_double_click(property: &[u8]) -> Option<WindowDoubleClickConfig> {
    let big_endian = match *property.first()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let card16 = |at: usize| {
        let bytes = property.get(at..at.checked_add(2)?)?.try_into().ok()?;
        Some(usize::from(if big_endian {
            u16::from_be_bytes(bytes)
        } else {
            u16::from_le_bytes(bytes)
        }))
    };
    let card32 = |at: usize| {
        let bytes = property.get(at..at.checked_add(4)?)?.try_into().ok()?;
        Some(if big_endian {
            u32::from_be_bytes(bytes)
        } else {
            u32::from_le_bytes(bytes)
        })
    };
    let padded = |len: usize| len.checked_next_multiple_of(4);

    let (mut time, mut distance) = (None, None);
    let mut at = 12;
    for _ in 0..card32(8)? {
        let kind = *property.get(at)?;
        let name_len = card16(at + 2)?;
        let name = property.get(at + 4..at + 4 + name_len)?;
        // The name, its padding and the last-change serial.
        at = at.checked_add(4 + padded(name_len)? + 4)?;
        match kind {
            0 => {
                let value = card32(at)? as i32;
                match name {
                    b"Net/DoubleClickTime" => time = Some(value),
                    b"Net/DoubleClickDistance" => distance = Some(value),
                    _ => {}
                }
                at = at.checked_add(4)?;
            }
            1 => {
                let len = usize::try_from(card32(at)?).ok()?;
                at = at.checked_add(4)?.checked_add(padded(len)?)?;
            }
            2 => at = at.checked_add(8)?,
            _ => return None,
        }
    }
    if time.is_none() && distance.is_none() {
        return None;
    }
    let default = WindowDoubleClickConfig::default();
    Some(WindowDoubleClickConfig {
        interval_secs: time
            .filter(|millis| *millis > 0)
            .map_or(default.interval_secs, |millis| f64::from(millis) / 1000.0),
        slop_logical: distance
            .filter(|pixels| *pixels >= 0)
            .map_or(default.slop_logical, |pixels| pixels as f32),
    })
}

#[cfg(feature = "x11")]
pub(super) mod x11 {
    use std::ffi::{CString, c_int, c_long, c_void};
    use std::ptr::{NonNull, null_mut};

    use acacia_window::WindowDoubleClickConfig;
    use x11_dl::xlib::{self, Xlib};

    /// The most a property read asks the server for, in 32-bit words. A
    /// desktop's settings take a few kilobytes.
    const MAX_WORDS: c_long = 1 << 16;

    /// Reads the XSETTINGS manager's settings over winit's own connection.
    pub(in crate::event_loop) struct XSettings {
        xlib: Xlib,
        display: NonNull<xlib::Display>,
        /// `_XSETTINGS_S<screen>`, the selection the screen's manager owns.
        selection: xlib::Atom,
        /// `_XSETTINGS_SETTINGS`, the manager window's property and its type.
        settings: xlib::Atom,
    }

    impl XSettings {
        /// None when libX11 does not load.
        ///
        /// # Safety
        ///
        /// `display` is a live Xlib display that outlives every read, used
        /// only on this thread.
        pub(in crate::event_loop) unsafe fn new(display: NonNull<c_void>, screen: c_int) -> Option<Self> {
            let xlib = Xlib::open().ok()?;
            let display = display.cast::<xlib::Display>();
            let selection = CString::new(format!("_XSETTINGS_S{screen}")).ok()?;
            // SAFETY: the caller keeps the display live, and both names are
            // NUL-terminated.
            let (selection, settings) = unsafe {
                (
                    (xlib.XInternAtom)(display.as_ptr(), selection.as_ptr(), xlib::False),
                    (xlib.XInternAtom)(display.as_ptr(), c"_XSETTINGS_SETTINGS".as_ptr(), xlib::False),
                )
            };
            Some(Self {
                xlib,
                display,
                selection,
                settings,
            })
        }

        /// The limits the screen's manager serves; None while no manager
        /// runs or it states neither.
        pub(in crate::event_loop) fn double_click(&self) -> Option<WindowDoubleClickConfig> {
            super::xsettings_double_click(&self.read()?)
        }

        fn read(&self) -> Option<Vec<u8>> {
            let display = self.display.as_ptr();
            // SAFETY: `new`'s caller keeps the display live.
            let manager = unsafe { (self.xlib.XGetSelectionOwner)(display, self.selection) };
            if manager == 0 {
                return None;
            }
            let (mut kind, mut format, mut items, mut after) = (0, 0, 0, 0);
            let mut data = null_mut();
            // SAFETY: the display is live and every output is a local.
            let status = unsafe {
                (self.xlib.XGetWindowProperty)(
                    display,
                    manager,
                    self.settings,
                    0,
                    MAX_WORDS,
                    xlib::False,
                    self.settings,
                    &mut kind,
                    &mut format,
                    &mut items,
                    &mut after,
                    &mut data,
                )
            };
            if data.is_null() {
                return None;
            }
            let whole = status == c_int::from(xlib::Success) && kind == self.settings && format == 8 && after == 0;
            // SAFETY: a format-8 property answers `items` bytes at `data`.
            let bytes = whole.then(|| unsafe { std::slice::from_raw_parts(data, items as usize) }.to_vec());
            // SAFETY: `data` is the reply Xlib allocated, freed once.
            unsafe { (self.xlib.XFree)(data.cast()) };
            bytes
        }
    }
}
