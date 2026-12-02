use crate::property::FontStyle;

/// One `@font-face` rule defining a custom font family and face source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FontFaceRule {
    pub family: String,
    pub src: String,
    pub weight: u16,
    pub style: FontStyle,
}
