//! The user-agent stylesheets: what every document is styled with before
//! any author rule.

use std::sync::LazyLock;

use crate::parser::Stylesheet;

const UA_CSS: &str = r#"
html, body, div, p, h1, h2, h3, h4, h5, h6, ul, ol, dl, dt, dd,
section, article, nav, aside, header, footer, main, figure, figcaption,
hgroup, search,
blockquote, pre, form, fieldset, legend, hr, address, details, summary,
optgroup, dialog,
path, circle, line, rect, option, menu { display: block; }
[popover] { display: block; position: fixed; position-area: bottom span-right; }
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
dialog:not(:open), [popover]:not(:popover-open) { display: none; }
dialog:modal {
    position: fixed;
    overflow: auto;
    inset-block: 0;
    max-width: calc(100% - 6px - 2em);
    max-height: calc(100% - 6px - 2em);
}
li { display: list-item; }
details > summary:first-of-type { display: list-item; list-style: disclosure-closed inside; padding-left: 0.859375em; }
details:open > summary:first-of-type { list-style-type: disclosure-open; }
progress, meter, button, input, select, textarea { display: inline-block; }
input[type="hidden" i] { display: none; }
head, style, script, link, meta, title, template { display: none; }
[hidden]:not([hidden="false"]) { display: none; }

body { margin: 8px; }
h1 { font-size: 2em; font-weight: 700; margin: 0.67em 0; }
h2 { font-size: 1.5em; font-weight: 700; margin: 0.83em 0; }
h3 { font-size: 1.17em; font-weight: 700; margin: 1em 0; }
h4 { font-size: 1em; font-weight: 700; margin: 1.33em 0; }
h5 { font-size: 0.83em; font-weight: 700; margin: 1.67em 0; }
h6 { font-size: 0.67em; font-weight: 700; margin: 2.33em 0; }
p, ul, ol, menu, dl, pre, blockquote, figure { margin: 1em 0; }
blockquote, figure { margin-left: 40px; margin-right: 40px; }
ul, ol, menu { padding-left: 40px; }
select > menu { margin: 0; padding: 0; }
dd { margin-left: 40px; }
fieldset {
    margin: 0 2px;
    padding: 0.35em 0.75em 0.625em;
    border-width: 2px;
    border-style: solid;
    border-color: #c0c0c0;
}
strong, b { font-weight: 700; }
em, i, cite, dfn, var { font-style: italic; }
u, ins { text-decoration-line: underline; }
s, del { text-decoration-line: line-through; }
abbr[title] { text-decoration-line: underline; text-decoration-style: dotted; }
mark { background-color: #ffff00; color: #000000; }
q::before { content: "\201C"; }
q::after { content: "\201D"; }
bdi, output { unicode-bidi: isolate; }
bdo { unicode-bidi: bidi-override; }
[dir]:dir(ltr), bdi:dir(ltr), input[type="tel" i]:dir(ltr) { direction: ltr; }
[dir]:dir(rtl), bdi:dir(rtl) { direction: rtl; }
[dir="auto" i] { unicode-bidi: plaintext; }
small { font-size: 0.83em; }
sub { font-size: 0.83em; vertical-align: sub; }
sup { font-size: 0.83em; vertical-align: super; }
code, pre, samp { font-family: monospace; }
pre { white-space: pre; }
a[href] { color: #0000ee; text-decoration-line: underline; cursor: pointer; }
hr { border-style: solid; border-width: 1px; margin: 0.5em 0; }
table { display: table; box-sizing: border-box; border-spacing: 2px; }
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
input, select, button, textarea { font: 0.8333333rem system-ui; }
input[type="checkbox" i], input[type="radio" i] {
    box-sizing: border-box;
    width: 0.975em;
    height: 0.975em;
    margin: 0.22500001em 0.22500001em 0.22500001em 0.3em;
}
input[type="radio" i] { margin: 0.22500001em 0.22500001em 0 0.375em; }
input[type="range" i] { width: 9.675em; height: 1.2em; margin: 0.15em; }
input[type="search" i] { box-sizing: border-box; }
progress { box-sizing: border-box; width: 10em; height: 1em; vertical-align: -0.2em; }
meter { box-sizing: border-box; width: 5em; height: 1em; vertical-align: -0.2em; }
input, button, select, textarea, progress, meter { appearance: auto; }
"#;

const UA_CONTROL_DEFAULTS_CSS: &str = r#"
button, input[type="button" i], input[type="submit" i], input[type="reset" i] {
    box-sizing: border-box;
    background-color: #efefef;
    border-width: 2px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    padding: 1px 6px;
    color: #000000;
    cursor: default;
}
input, textarea {
    background-color: #ffffff;
    border-width: 2px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    padding: 1px 2px;
    color: #000000;
    cursor: text;
}
textarea { border-width: 1px; padding: 2px; }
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
input[type="checkbox" i], input[type="radio" i], input[type="range" i] {
    padding: 0;
    border-width: 0;
    background-color: transparent;
    cursor: default;
}
input[type="color" i] {
    box-sizing: border-box;
    width: 3.75em;
    height: 2.025em;
    padding: 1px 2px;
    background-color: #efefef;
    cursor: default;
}
input[type="date" i], input[type="month" i], input[type="week" i], input[type="time" i],
input[type="datetime-local" i] {
    padding-right: 1.65em;
    white-space: pre;
    cursor: default;
}
input[type="file" i] {
    padding: 0;
    border-width: 0;
    background-color: transparent;
    white-space: pre;
    cursor: default;
}
"#;

pub(super) static UA_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_CSS).expect("UA stylesheet must parse"));

const ENGINE_ELEMENTS_CSS: &str = include_str!("engine_elements.css");

pub(super) static UA_ENGINE_ELEMENTS_STYLESHEET: LazyLock<Stylesheet> = LazyLock::new(|| {
    crate::parser::parse_stylesheet(ENGINE_ELEMENTS_CSS).expect("engine elements stylesheet must parse")
});

pub(super) static UA_CONTROL_DEFAULTS_STYLESHEET: LazyLock<Stylesheet> = LazyLock::new(|| {
    crate::parser::parse_stylesheet(UA_CONTROL_DEFAULTS_CSS).expect("UA control defaults stylesheet must parse")
});

const UA_BASE_SELECT_CSS: &str = r#"
select { min-width: 1.8000001em; min-height: 1.8000001em; }
"#;

pub(super) static UA_BASE_SELECT_STYLESHEET: LazyLock<Stylesheet> = LazyLock::new(|| {
    crate::parser::parse_stylesheet(UA_BASE_SELECT_CSS).expect("UA base-select stylesheet must parse")
});

const UA_TOOLTIP_CSS: &str = r#"
* {
    display: block;
    position-area: top;
    position-try-fallbacks: flip-block;
    margin: 0.375rem 0;
    padding: 0.25rem 0.5rem;
    max-width: 16.25rem;
    font-size: 0.75rem;
    color: #f0f0f5;
    background-color: #1c1d24;
    border-width: 1px;
    border-style: solid;
    border-color: #3a3d4a;
    border-radius: 4px;
    pointer-events: none;
}
*:not(:open) { display: none; }
"#;

pub(super) static UA_TOOLTIP_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_TOOLTIP_CSS).expect("UA tooltip stylesheet must parse"));

/// The popup a color or date-like input picks its value in.
const UA_PICKER_CSS: &str = r#"
* {
    display: flex;
    flex-direction: row;
    align-items: flex-start;
    gap: 0.75rem;
    position-area: bottom span-right;
    position-try-fallbacks: flip-block;
    margin: 0.125rem 0;
    padding: 0.5rem;
    font-size: 0.8125rem;
    line-height: 1.2;
    color: #1c1d24;
    background-color: #ffffff;
    border-width: 1px;
    border-style: solid;
    border-color: #767676;
    border-radius: 4px;
    cursor: default;
    user-select: none;
}
*:not(:open) { display: none; }
"#;

pub(super) static UA_PICKER_STYLESHEET: LazyLock<Stylesheet> =
    LazyLock::new(|| crate::parser::parse_stylesheet(UA_PICKER_CSS).expect("UA picker stylesheet must parse"));

/// The button a file input draws before the files it holds, styled as the
/// input's `::file-selector-button`. Its font and colour are the input's
/// unless a rule says otherwise, as a browser's are.
const UA_FILE_SELECTOR_BUTTON_CSS: &str = r#"
*::file-selector-button {
    margin-right: 0.3em;
    padding: 0.15em 0.525em;
    background-color: #efefef;
    border-width: 1px;
    border-style: solid;
    border-color: #767676;
    border-radius: 2px;
    white-space: nowrap;
}
"#;

pub(super) static UA_FILE_SELECTOR_BUTTON_STYLESHEET: LazyLock<Stylesheet> = LazyLock::new(|| {
    crate::parser::parse_stylesheet(UA_FILE_SELECTOR_BUTTON_CSS).expect("UA file selector button stylesheet must parse")
});

/// What an input's picker holds: the colour area and its strips, the
/// calendar, the month grid and the hour, minute and second grids. Only the runtime's own
/// nodes inside a picker are matched against it.
const UA_PICKER_PARTS_CSS: &str = r#"
[part="color"], [part="calendar"], [part="months"] { order: 0; }
[part="time"] { order: 1; }
[part="color"] { display: flex; flex-direction: column; gap: 0.5rem; width: 12.5rem; }
[part="area"] {
    position: relative;
    height: 9.375rem;
    border-radius: 2px;
    background-image: linear-gradient(to top, #000000, rgba(0, 0, 0, 0)),
        linear-gradient(to right, #ffffff, rgba(255, 255, 255, 0));
}
[part="hue"], [part="alpha"] { position: relative; height: 0.75rem; border-radius: 0.375rem; }
[part="hue"] {
    background-image: linear-gradient(to right, #ff0000, #ffff00, #00ff00, #00ffff, #0000ff, #ff00ff, #ff0000);
}
[part="area-thumb"], [part="strip-thumb"] {
    position: absolute;
    box-sizing: border-box;
    border-width: 2px;
    border-style: solid;
    border-color: #ffffff;
    box-shadow: 0 0 0 1px rgba(0, 0, 0, 0.5);
}
[part="area-thumb"] { width: 0.75rem; height: 0.75rem; margin: -0.375rem 0 0 -0.375rem; border-radius: 0.375rem; }
[part="strip-thumb"] { top: -0.125rem; width: 0.5rem; height: 1rem; margin-left: -0.25rem; border-radius: 0.1875rem; }
[part="value"] { font-family: monospace; text-align: center; }
[part="calendar"], [part="months"] { display: flex; flex-direction: column; gap: 0.25rem; }
[part="header"] { display: flex; flex-direction: row; align-items: center; justify-content: space-between; }
[part="title"] { font-weight: 700; }
[part="nav"] { padding: 0.125rem 0.5rem; border-radius: 4px; }
[part="grid"] { display: grid; grid-template-columns: repeat(7, 1.75rem); }
[part="grid"][data-weeks] { grid-template-columns: repeat(8, 1.75rem); }
[part="grid"]:not([data-weeks]) > [part="week"] { display: none; }
[part="month-grid"] { display: grid; grid-template-columns: repeat(3, 3.5rem); gap: 0.125rem; }
[part="weekday"], [part="week"] { padding: 0.25rem 0; text-align: center; font-size: 0.6875rem; color: #6b6e7a; }
[part="day"], [part="month"], [part="time-cell"] { padding: 0.25rem 0; text-align: center; border-radius: 4px; }
[part="day"][data-outside] { color: #9a9ca5; }
[part="time"] { display: flex; flex-direction: row; gap: 0.5rem; }
[part="hours"], [part="minutes"], [part="seconds"] { display: grid; gap: 0.125rem; align-content: start; }
[part="hours"] { grid-template-columns: repeat(4, 1.75rem); }
[part="minutes"], [part="seconds"] { grid-template-columns: repeat(6, 1.75rem); }
[aria-disabled="true"] { color: #c4c5cc; }
[aria-selected="true"] { color: #ffffff; background-color: #2f6fed; }
[data-active] { outline-width: 2px; outline-style: solid; outline-color: #2f6fed; outline-offset: -2px; }
[part][hidden], [hidden] { display: none; }
"#;

pub(super) static UA_PICKER_PARTS_STYLESHEET: LazyLock<Stylesheet> = LazyLock::new(|| {
    crate::parser::parse_stylesheet(UA_PICKER_PARTS_CSS).expect("UA picker parts stylesheet must parse")
});

pub(super) fn ua_stylesheets() -> [&'static Stylesheet; 4] {
    [
        &*UA_STYLESHEET,
        &*UA_ENGINE_ELEMENTS_STYLESHEET,
        &*UA_CONTROL_DEFAULTS_STYLESHEET,
        &*UA_BASE_SELECT_STYLESHEET,
    ]
}
