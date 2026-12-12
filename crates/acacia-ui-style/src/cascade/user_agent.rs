//! The user-agent stylesheets: what every document is styled with before
//! any author rule.

use std::sync::LazyLock;

use crate::parser::Stylesheet;

const UA_CSS: &str = r#"
html, body, div, p, h1, h2, h3, h4, h5, h6, ul, ol, dl, dt, dd,
section, article, nav, aside, header, footer, main, figure, figcaption,
blockquote, pre, form, fieldset, legend, hr, address, details, summary,
optgroup, acacia-tabs, acacia-split-view, dialog,
acacia-tab, acacia-tab-panel, path, circle, line, rect, option, menu { display: block; }
[popover] { display: block; position-area: bottom span-right; }
[popover="hint"] { position-area: top; position-try-fallbacks: flip-block; }
dialog {
    position: absolute;
    inset-inline-start: 0;
    inset-inline-end: 0;
    width: fit-content;
    height: fit-content;
    margin: auto;
    border: solid;
    padding: 1em;
}
dialog:modal {
    position: fixed;
    overflow: auto;
    inset-block: 0;
    max-width: calc(100% - 6px - 2em);
    max-height: calc(100% - 6px - 2em);
}
li { display: list-item; }
details > summary:first-of-type { display: list-item; list-style: disclosure-closed inside; padding-left: 1.25em; }
details:open > summary:first-of-type { list-style-type: disclosure-open; }
progress, button, input, select, textarea { display: inline-block; }
input[type="hidden" i] { display: none; }
kbd[acacia-input-action] { display: inline-block; }
head, style, script, link, meta, title, template { display: none; }
[hidden]:not([hidden="false"]) { display: none; }

body { margin: 8px; }
h1 { font-size: 2em; font-weight: 700; margin: 0.67em 0; }
h2 { font-size: 1.5em; font-weight: 700; margin: 0.83em 0; }
h3 { font-size: 1.17em; font-weight: 700; margin: 1em 0; }
h4 { font-size: 1em; font-weight: 700; margin: 1.33em 0; }
h5 { font-size: 0.83em; font-weight: 700; margin: 1.67em 0; }
h6 { font-size: 0.67em; font-weight: 700; margin: 2.33em 0; }
p, ul, ol, dl, pre, blockquote, figure { margin: 1em 0; }
blockquote, figure { margin-left: 40px; margin-right: 40px; }
ul, ol { padding-left: 40px; }
dd { margin-left: 40px; }
fieldset {
    margin: 0 2px;
    padding: 0.35em 0.75em 0.625em;
    border-width: 1px;
    border-style: solid;
    border-color: #c0c0c0;
}
strong, b { font-weight: 700; }
em, i { font-style: italic; }
u { text-decoration-line: underline; }
s { text-decoration-line: line-through; }
bdi { unicode-bidi: isolate; }
bdo { unicode-bidi: bidi-override; }
[dir]:dir(ltr), bdi:dir(ltr), input[type="tel" i]:dir(ltr) { direction: ltr; }
[dir]:dir(rtl), bdi:dir(rtl) { direction: rtl; }
[dir="auto" i] { unicode-bidi: plaintext; }
small { font-size: 0.83em; }
sub { font-size: 0.83em; vertical-align: sub; }
sup { font-size: 0.83em; vertical-align: super; }
code, pre { font-family: monospace; }
pre { white-space: pre; }
a[href] { color: #0000ee; text-decoration-line: underline; cursor: pointer; }
hr { border-style: solid; border-width: 1px; margin: 0.5em 0; }
table { display: table; border-spacing: 2px; }
caption { display: table-caption; text-align: center; }
colgroup { display: table-column-group; }
col { display: table-column; }
thead { display: table-header-group; }
tbody { display: table-row-group; }
tfoot { display: table-footer-group; }
tr { display: table-row; }
th, td { display: table-cell; padding: 1px; }
thead, tbody, tfoot, table > tr { vertical-align: middle; }
tr, td, th { vertical-align: inherit; }
th { font-weight: 700; text-align: center; }

input { touch-action: none; }
input, button, select, textarea, progress, meter, acacia-split-view { appearance: auto; }
acacia-list-view, acacia-tree-view, table[acacia-items] { position: relative; display: block; overflow-y: auto; }
table[acacia-items] > thead { display: block; }
table[acacia-items] tr { display: flex; flex-direction: row; }
table[acacia-items] > thead > tr { min-height: 24px; flex-shrink: 0; }
table[acacia-items] th, table[acacia-items] td { display: block; overflow: hidden; }
table[acacia-items] > tbody { display: none; }
th[acacia-sortable] { cursor: pointer; }
"#;

const UA_CONTROL_DEFAULTS_CSS: &str = r#"
button, input[type="button" i], input[type="submit" i], input[type="reset" i] {
    box-sizing: border-box;
    background-color: #efefef;
    border-width: 1px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    padding: 1px 6px;
    color: #000000;
    cursor: default;
}
input, textarea {
    background-color: #ffffff;
    border-width: 1px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    padding: 1px 2px;
    color: #000000;
    cursor: text;
}
select {
    box-sizing: border-box;
    background-color: #efefef;
    border-width: 1px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    padding: 1px 4px;
    color: #000000;
}
input[type="checkbox"], input[type="radio"], input[type="range"] {
    padding: 0;
    border-width: 0;
    background-color: transparent;
    cursor: default;
}
"#;

pub(super) static UA_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_CSS).expect("UA stylesheet must parse"));

pub(super) static UA_CONTROL_DEFAULTS_STYLESHEET: LazyLock<Stylesheet> = LazyLock::new(|| {
    crate::parser::parse_stylesheet(UA_CONTROL_DEFAULTS_CSS).expect("UA control defaults stylesheet must parse")
});

const UA_TOOLTIP_CSS: &str = r#"
*::-acacia-tooltip {
    display: block;
    position-area: top;
    position-try-fallbacks: flip-block;
    margin: 6px 0;
    padding: 4px 8px;
    max-width: 260px;
    font-size: 12px;
    color: #f0f0f5;
    background-color: #1c1d24;
    border-width: 1px;
    border-style: solid;
    border-color: #3a3d4a;
    border-radius: 4px;
    pointer-events: none;
}
"#;

pub(super) static UA_TOOLTIP_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_TOOLTIP_CSS).expect("UA tooltip stylesheet must parse"));

pub(super) fn ua_stylesheets() -> [&'static Stylesheet; 2] {
    [&*UA_STYLESHEET, &*UA_CONTROL_DEFAULTS_STYLESHEET]
}
