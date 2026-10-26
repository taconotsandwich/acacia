//! The built-in device layouts, shipped as the files in `layouts/`.

use crate::layout::LayoutTable;

/// The built-in layouts, resolved: keyboard, mouse, gamepad and touch
/// screen. Without `action-maps` there is no layout file parser, and every
/// device is only its own layout.
pub fn builtin_layouts() -> LayoutTable {
    #[cfg(feature = "action-maps")]
    {
        // Embedded as bytes: they are data the engine ships, read by the
        // layout parser, not text a test inspects.
        const FILES: [&[u8]; 4] = [
            include_bytes!("../layouts/Keyboard.acaciadata"),
            include_bytes!("../layouts/Mouse.acaciadata"),
            include_bytes!("../layouts/Gamepad.acaciadata"),
            include_bytes!("../layouts/TouchScreen.acaciadata"),
        ];
        static BUILTIN: std::sync::OnceLock<LayoutTable> = std::sync::OnceLock::new();
        BUILTIN
            .get_or_init(|| {
                let files = FILES
                    .iter()
                    .map(|bytes| {
                        let source =
                            std::str::from_utf8(bytes).expect("built-in layout files are UTF-8");
                        crate::layout::LayoutFile::parse(source)
                            .expect("built-in layout files parse")
                    })
                    .collect();
                LayoutTable::new(files).expect("built-in layouts resolve")
            })
            .clone()
    }
    #[cfg(not(feature = "action-maps"))]
    LayoutTable::default()
}

#[cfg(all(test, feature = "action-maps"))]
#[path = "tests/layouts/mod.rs"]
mod tests;
