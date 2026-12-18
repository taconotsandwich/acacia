// -----------------------------------------------------------------------
// Derived visual ordering: `order` moves a flex item in the one traversal
// layout, paint and hit testing share, and moves nothing in the document.
// -----------------------------------------------------------------------

pub const ORDERED_ROW: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
body { display: flex; }
div { width: 60px; height: 60px; }
#a { background-color: red; order: 2; }
#a.first { order: -1; }
#b { background-color: lime; }
#c { background-color: blue; }
</style></head><body><div id="a"></div><div id="b"></div><div id="c"></div></body></html>"#;
