macro_rules! editor_icons {
    ($($constant:ident => $name:literal),+ $(,)?) => {
        pub struct EditorIcons;

        impl EditorIcons {
            $(pub const $constant: &'static str = concat!("editor:", $name);)+

            pub const ALL: &'static [&'static str] = &[$(Self::$constant),+];

            pub fn name(icon: &str) -> Option<&'static str> {
                match icon {
                    $(Self::$constant => Some($name),)+
                    _ => None,
                }
            }
        }
    };
}

editor_icons! {
    CAMERA => "camera",
    PHOTO => "photo",
    CUBE => "cube",
    CIRCLE_STACK => "circle-stack",
    LIGHT_BULB => "light-bulb",
    SUN => "sun",
    MOON => "moon",
    MUSICAL_NOTE => "musical-note",
    SPEAKER_WAVE => "speaker-wave",
    FILM => "film",
    SPARKLES => "sparkles",
    MAP => "map",
    MAP_PIN => "map-pin",
    FLAG => "flag",
    RECTANGLE_GROUP => "rectangle-group",
    SQUARES_2X2 => "squares-2x2",
    SQUARE_2_STACK => "square-2-stack",
    ARROWS_POINTING_OUT => "arrows-pointing-out",
    IDENTIFICATION => "identification",
    SHIELD_CHECK => "shield-check",
    TAG => "tag",
    SWATCH => "swatch",
    DOCUMENT => "document",
    DOCUMENT_TEXT => "document-text",
    SCRIPT => "code-bracket",
    NO_SYMBOL => "no-symbol",
    BARS_ARROW_DOWN => "bars-arrow-down",
    ADJUSTMENTS_HORIZONTAL => "adjustments-horizontal",
    SHARE => "share",
    SIGNAL => "signal",
    PENCIL_SQUARE => "pencil-square",
    LINK => "link",
}
