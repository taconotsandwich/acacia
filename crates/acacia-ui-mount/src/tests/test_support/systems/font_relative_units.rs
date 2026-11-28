// -----------------------------------------------------------------------
// Font-relative invalidation: a changed font size restyles what measured
// itself against it
// -----------------------------------------------------------------------

/// The stylesheet both passes of the `em` test use, with the root font size
/// set to `size`: an element that measures itself in `em`, an element that
/// pins its own font size, and one under that which measures nothing
/// element-dependent.
pub fn font_size_css(size: &str) -> String {
    format!(
        "#root {{ font-size: {size}; }} #reader {{ width: 2em; }} \
         #pinned {{ font-size: 12px; }} #deep {{ width: 1px; }}"
    )
}

/// That stylesheet in a document that writes all four elements.
pub fn font_size_document(size: &str) -> crate::CompiledUiDocument {
    crate::test_support::document(&format!(
        r#"
            <html>
              <head><style>{}</style></head>
              <body>
                <div id="root">
                  <div id="reader"></div>
                  <div id="pinned"><div id="deep"></div></div>
                </div>
              </body>
            </html>
        "#,
        font_size_css(size)
    ))
}

/// The stylesheet both passes of the `rem` test use, with the root font size
/// set to `size`: a `rem` reader and a bystander under an element that pins
/// its own font size, so the font size they inherit never changes.
///
/// The runtime document is the `<body>` subtree, so `body` is the root element
/// whose font size every `rem` under it stands for.
pub fn root_font_size_css(size: &str) -> String {
    format!(
        "body {{ font-size: {size}; }} #pinned {{ font-size: 12px; }} \
         #reader {{ width: 2rem; }} #bystander {{ width: 1px; }}"
    )
}

/// That stylesheet in a document that writes all three elements.
pub fn root_font_size_document(size: &str) -> crate::CompiledUiDocument {
    crate::test_support::document(&format!(
        r#"
            <html>
              <head><style>{}</style></head>
              <body>
                <div id="pinned">
                  <div id="reader"></div>
                  <div id="bystander"></div>
                </div>
              </body>
            </html>
        "#,
        root_font_size_css(size)
    ))
}
