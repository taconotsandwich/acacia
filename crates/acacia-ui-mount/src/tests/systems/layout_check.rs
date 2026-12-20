//! The layout check: pages whose expected boxes are written in the page, laid
//! out by the engine's own UI pipeline and compared with those boxes.
//!
//! The pages are the box-based CSS tests of the Web Platform Tests
//! (`tests/layout-check/wpt`) and fixtures written here with the same
//! attributes (`tests/layout-check/fixtures`). A page names the elements to
//! check with `checkLayout(selector)` and writes what each element's box must
//! be in `data-expected-*` and `data-offset-*` attributes, which the specs'
//! `check-layout-th.js` reads from `offsetWidth`, `offsetLeft` and the rest of
//! CSSOM View. The same values are read here from the layout before paint
//! snaps it to device pixels, and compared at the tolerance that script uses:
//! a box is right when it is within a pixel of what the page says.
//!
//! The pages' scripts do not run: the page is laid out as written, less its
//! scripts, with the viewport the Web Platform Tests use (800 by 600) and the
//! Ahem font they use.

use std::path::{Path, PathBuf};

use acacia_ui_text::FontSystem;

use crate::systems::scroll::content_extent_for;
use crate::test_support::systems::mount_document;
use crate::{MountedUIInstance, UIDocumentStore};

const VIEWPORT: [u32; 2] = [800, 600];

/// The pages and what they need, from the crate's root.
fn check_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/layout-check")
}

/// The sheet that declares the Ahem family from `/fonts/Ahem.ttf`; the engine
/// registers that font for every page, so the link is left out.
const AHEM_SHEET: &str = "/fonts/ahem.css";

/// How far from what a page says a box may be: the script's own bound.
const TOLERANCE: f32 = 1.0;

/// One value a page's element has the wrong box for.
#[derive(Debug, PartialEq)]
struct Mismatch {
    element: String,
    attribute: String,
    expected: String,
    actual: String,
}

/// The markup the engine mounts for a page, and the selectors its
/// `checkLayout` calls name, in call order.
#[derive(Debug, PartialEq)]
struct Prepared {
    markup: String,
    selectors: Vec<String>,
}

/// The value of attribute `name` in the start tag `tag`.
fn attribute_of(tag: &str, name: &str) -> Option<String> {
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let start = from + found;
        from = start + name.len();
        let before_ok = start == 0 || lower.as_bytes()[start - 1].is_ascii_whitespace();
        let rest = tag[from..].trim_start();
        let Some(rest) = rest.strip_prefix('=') else {
            continue;
        };
        if !before_ok {
            continue;
        }
        let rest = rest.trim_start();
        let quote = rest.chars().next()?;
        if quote == '"' || quote == '\'' {
            let end = rest[1..].find(quote)?;
            return Some(rest[1..1 + end].to_owned());
        }
        let end = rest
            .find(|c: char| c.is_ascii_whitespace() || c == '>')
            .unwrap_or(rest.len());
        return Some(rest[..end].to_owned());
    }
    None
}

/// A script read token by token: the statements a page may hold.
struct Script<'a> {
    rest: &'a str,
}

impl<'a> Script<'a> {
    /// Takes `token` if it comes next, after whitespace.
    fn eat(&mut self, token: &str) -> bool {
        match self.rest.trim_start().strip_prefix(token) {
            Some(rest) => {
                self.rest = rest;
                true
            }
            None => false,
        }
    }

    fn expect(&mut self, token: &str) -> Result<(), String> {
        if self.eat(token) {
            Ok(())
        } else {
            Err(format!(
                "the script holds more than checkLayout: `{}`",
                self.rest.trim()
            ))
        }
    }

    /// `checkLayout('selector')` or `checkLayoutForAnchorPos('selector')`,
    /// or with a second argument of `true` or `false`, which only says
    /// whether the test is done after it.
    fn check_call(&mut self, selectors: &mut Vec<String>) -> Result<bool, String> {
        if !self.eat("checkLayoutForAnchorPos") && !self.eat("checkLayout") {
            return Ok(false);
        }
        self.expect("(")?;
        let rest = self.rest.trim_start();
        let quote = rest
            .chars()
            .next()
            .filter(|c| *c == '"' || *c == '\'')
            .ok_or("checkLayout is not given a string literal")?;
        let end = rest[1..].find(quote).ok_or("an unterminated checkLayout selector")?;
        let selector = &rest[1..1 + end];
        if selector.contains('\\') {
            return Err("a checkLayout selector holds an escape".to_owned());
        }
        selectors.push(selector.to_owned());
        self.rest = &rest[end + 2..];
        if self.eat(",") && !self.eat("true") && !self.eat("false") {
            return Err("checkLayout is given more than a selector and whether it ends the test".to_owned());
        }
        self.expect(")")?;
        Ok(true)
    }

    /// Reads every statement of the script, pushing the selectors of its
    /// `checkLayout` calls. The statements allowed are `checkLayout(…)`,
    /// `checkLayoutForAnchorPos(…)`, `setup({ explicit_done: true })`,
    /// `addEventListener('load', () => …)` and either wrapped in
    /// `document.fonts.ready.then(() => …)`, which the engine's fonts have
    /// always answered.
    fn read(mut self, selectors: &mut Vec<String>) -> Result<(), String> {
        loop {
            while self.eat(";") {}
            if self.rest.trim().is_empty() {
                return Ok(());
            }
            if self.eat("setup") {
                for token in ["(", "{", "explicit_done", ":", "true", "}", ")"] {
                    self.expect(token)?;
                }
            } else if self.eat("document.fonts.ready.then") {
                for token in ["(", "(", ")", "=>"] {
                    self.expect(token)?;
                }
                let braced = self.eat("{");
                if !self.check_call(selectors)? {
                    return Err("the script holds more than checkLayout".to_owned());
                }
                if braced {
                    self.eat(";");
                    self.expect("}")?;
                }
                self.expect(")")?;
            } else if self.eat("addEventListener") {
                self.expect("(")?;
                if !self.eat("'load'") && !self.eat("\"load\"") {
                    return Err("the script holds more than checkLayout".to_owned());
                }
                for token in [",", "(", ")", "=>"] {
                    self.expect(token)?;
                }
                let braced = self.eat("{");
                if !self.check_call(selectors)? {
                    return Err("the script holds more than checkLayout".to_owned());
                }
                if braced {
                    self.eat(";");
                    self.expect("}")?;
                }
                self.expect(")")?;
            } else if self.eat("function") {
                for token in ["onload", "(", ")", "{"] {
                    self.expect(token)?;
                }
                while self.eat(";") {}
                if self.eat("document.fonts.ready.then") {
                    for token in ["(", "(", ")", "=>"] {
                        self.expect(token)?;
                    }
                    let braced = self.eat("{");
                    if !self.check_call(selectors)? {
                        return Err("the script holds more than checkLayout".to_owned());
                    }
                    if braced {
                        self.eat(";");
                        self.expect("}")?;
                    }
                    self.expect(")")?;
                } else if !self.check_call(selectors)? {
                    return Err("the script holds more than checkLayout".to_owned());
                }
                while self.eat(";") {}
                self.expect("}")?;
            } else if self.eat("onload") {
                self.expect("(")?;
                self.expect(")")?;
            } else if !self.check_call(selectors)? {
                return Err(format!(
                    "the script holds more than checkLayout: `{}`",
                    self.rest.trim()
                ));
            }
        }
    }
}

fn check_calls(script: &str, selectors: &mut Vec<String>) -> Result<(), String> {
    Script { rest: script }.read(selectors)
}

/// A page's markup less its scripts and `onload` handlers, with each
/// stylesheet link replaced by the sheet it names.
fn prepare(path: &Path, source: &str) -> Result<Prepared, String> {
    let mut markup = String::with_capacity(source.len());
    let mut selectors = Vec::new();
    let mut rest = source;
    while let Some(open) = find_tag(rest, "<script") {
        markup.push_str(&rest[..open]);
        let after = &rest[open..];
        let close = after
            .to_ascii_lowercase()
            .find("</script>")
            .ok_or("an unterminated script")?;
        let tag_end = tag_end(after).ok_or("an unterminated script tag")?;
        check_calls(&after[tag_end + 1..close], &mut selectors)?;
        rest = &after[close + "</script>".len()..];
    }
    markup.push_str(rest);

    let mut out = String::with_capacity(markup.len());
    let mut rest = markup.as_str();
    while let Some(open) = rest.find('<') {
        out.push_str(&rest[..open]);
        let after = &rest[open..];
        let Some(end) = tag_end(after) else {
            rest = after;
            break;
        };
        let tag = &after[..=end];
        let lower = tag.to_ascii_lowercase();
        if lower.starts_with("<link")
            && attribute_of(tag, "rel").is_some_and(|rel| rel.eq_ignore_ascii_case("stylesheet"))
        {
            let href = attribute_of(tag, "href").ok_or("a stylesheet link without an href")?;
            if href != AHEM_SHEET {
                let sheet = match href.strip_prefix('/') {
                    Some(from_root) => check_root().join("wpt").join(from_root),
                    None => path.parent().unwrap_or(Path::new("")).join(&href),
                };
                let css = std::fs::read_to_string(&sheet).map_err(|error| format!("{}: {error}", sheet.display()))?;
                out.push_str("<style>");
                out.push_str(&css);
                out.push_str("</style>");
            }
        } else if let Some(handler) = attribute_of(tag, "onload") {
            check_calls(&handler, &mut selectors)?;
            out.push_str(&remove_attribute(tag, "onload"));
        } else if lower.starts_with("<html") && attribute_of(tag, "xmlns").is_some() {
            out.push_str(&remove_attribute(tag, "xmlns"));
        } else {
            out.push_str(tag);
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(Prepared { markup: out, selectors })
}

/// The position of the `>` that ends the tag `text` starts with: the first
/// one outside a quoted attribute value.
fn tag_end(text: &str) -> Option<usize> {
    let mut quote = None;
    for (at, c) in text.char_indices() {
        match (quote, c) {
            (None, '>') => return Some(at),
            (None, '"' | '\'') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            _ => {}
        }
    }
    None
}

/// The position of the next start tag `<name` in `text`, whatever its case.
fn find_tag(text: &str, name: &str) -> Option<usize> {
    let lower = text.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(name) {
        let at = from + found;
        let next = lower.as_bytes().get(at + name.len()).copied();
        if next.is_some_and(|byte| byte == b'>' || byte == b'/' || byte.is_ascii_whitespace()) {
            return Some(at);
        }
        from = at + name.len();
    }
    None
}

/// The tag `tag` without its attribute `name`.
fn remove_attribute(tag: &str, name: &str) -> String {
    let lower = tag.to_ascii_lowercase();
    let Some(start) = lower.find(name) else {
        return tag.to_owned();
    };
    let after = &tag[start + name.len()..];
    let after_eq = after.trim_start().strip_prefix('=').map_or(after, str::trim_start);
    let value_len = match after_eq.chars().next() {
        Some(quote @ ('"' | '\'')) => after_eq[1..].find(quote).map_or(after_eq.len(), |end| end + 2),
        _ => after_eq
            .find(|c: char| c.is_ascii_whitespace() || c == '>')
            .unwrap_or(after_eq.len()),
    };
    let consumed = tag.len() - start - (after_eq.len() - value_len);
    format!("{}{}", &tag[..start], &tag[start + consumed..])
}

/// The Ahem font the Web Platform Tests set their text in.
fn fonts() -> FontSystem {
    let mut fonts = FontSystem::new();
    let ahem = std::fs::read(check_root().join("wpt/fonts/Ahem.ttf")).expect("Ahem is kept with the pages");
    assert!(
        fonts.register_font_face("Ahem", 400, acacia_ui_style::FontStyle::Normal, ahem),
        "Ahem registers"
    );
    fonts
}

/// Every page under `dir`, by path.
fn pages_under(dir: &Path) -> Vec<PathBuf> {
    let mut pages = Vec::new();
    let mut pending = vec![dir.to_owned()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).unwrap_or_else(|error| panic!("{}: {error}", dir.display())) {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| matches!(extension, "html" | "htm" | "xht" | "xhtml"))
            {
                pages.push(path);
            }
        }
    }
    pages.sort();
    pages
}

/// The elements of the mounted page, in document order.
fn elements_in_order(state: &MountedUIInstance) -> Vec<u32> {
    let dom = state.dom();
    let mut order = Vec::new();
    let mut stack = vec![dom.root];
    while let Some(index) = stack.pop() {
        let node = &dom.nodes[index as usize];
        if node.is_element() {
            order.push(index);
        }
        stack.extend(node.children.iter().rev());
    }
    order
}

/// A name for an element in a failure: its tag, id and classes, under the
/// position of each ancestor among its parent's children.
fn describe(state: &MountedUIInstance, index: u32) -> String {
    let dom = state.dom();
    let mut parts = Vec::new();
    let mut current = Some(index);
    while let Some(at) = current {
        let node = &dom.nodes[at as usize];
        let mut part = node.tag.clone();
        if let Some(id) = &node.id {
            part.push('#');
            part.push_str(id);
        }
        for class in &node.classes {
            part.push('.');
            part.push_str(class);
        }
        if let Some(parent) = node.parent {
            let position = dom.nodes[parent as usize]
                .children
                .iter()
                .filter(|child| dom.nodes[**child as usize].is_element())
                .position(|child| *child == at)
                .unwrap_or(0);
            part.push_str(&format!(":{}", position + 1));
        }
        parts.push(part);
        current = node.parent;
    }
    parts.reverse();
    parts.join(" > ")
}

/// What CSSOM View reads for an element: its border box before paint rounds
/// it, and the offsets, client box and scroll extent derived from it.
struct Boxes<'a> {
    state: &'a MountedUIInstance,
}

impl Boxes<'_> {
    fn border_box(&self, index: u32) -> [f32; 4] {
        let rect = self.state.layout_rect(index);
        let size = self.state.layout_size(index);
        match (rect, size) {
            (Some(rect), Some([width, height])) => [rect.x, rect.y, width, height],
            _ => [0.0; 4],
        }
    }

    /// The border widths and scrollbar sizes layout resolved:
    /// `[left, top, right, bottom, scrollbar width, scrollbar height]`.
    fn edges(&self, index: u32) -> [f32; 6] {
        let taffy = self
            .state
            .view()
            .live_node(index)
            .and_then(|live| live.state().taffy_node);
        match taffy {
            Some(taffy) => {
                let (border, _, scrollbar) = self.state.layout_tree.final_edges(taffy);
                [
                    border.left,
                    border.top,
                    border.right,
                    border.bottom,
                    scrollbar.width,
                    scrollbar.height,
                ]
            }
            None => [0.0; 6],
        }
    }

    /// The nearest ancestor `offsetLeft` and `offsetTop` are measured from: a
    /// positioned ancestor or a table part, and nothing for the root, the
    /// `body`, and what is fixed, whose offsets are from the page's origin.
    fn offset_parent(&self, index: u32) -> Option<u32> {
        let dom = self.state.dom();
        let node = &dom.nodes[index as usize];
        let style = self.state.style(index);
        if matches!(node.tag.as_str(), "html" | "body") || style.position == acacia_ui_style::Position::Fixed {
            return None;
        }
        let mut current = node.parent;
        while let Some(at) = current {
            let ancestor = &dom.nodes[at as usize];
            if ancestor.tag == "body" || ancestor.tag == "html" {
                return None;
            }
            let positioned = self.state.style(at).position != acacia_ui_style::Position::Static;
            if positioned || matches!(ancestor.tag.as_str(), "td" | "th" | "table") {
                return Some(at);
            }
            current = ancestor.parent;
        }
        None
    }

    fn offset(&self, index: u32) -> [f32; 2] {
        let [x, y, ..] = self.border_box(index);
        match self.offset_parent(index) {
            Some(parent) => {
                let [parent_x, parent_y, ..] = self.border_box(parent);
                let edges = self.edges(parent);
                [x - (parent_x + edges[0]), y - (parent_y + edges[1])]
            }
            None => [x, y],
        }
    }

    fn is_inline_box(&self, index: u32) -> bool {
        let style = self.state.style(index);
        let replaced = matches!(
            self.state.dom().nodes[index as usize].tag.as_str(),
            "img" | "video" | "canvas" | "svg" | "input" | "button" | "select" | "textarea" | "iframe"
        );
        style.display == acacia_ui_style::Display::Inline && !replaced
    }

    /// The padding box less its scrollbars, which `clientWidth` and
    /// `clientHeight` read; the viewport for the root.
    fn client(&self, index: u32) -> [f32; 2] {
        if index == self.state.root() || self.state.dom().nodes[index as usize].tag == "html" {
            return [VIEWPORT[0] as f32, VIEWPORT[1] as f32];
        }
        if self.is_inline_box(index) {
            return [0.0, 0.0];
        }
        let [.., width, height] = self.border_box(index);
        let edges = self.edges(index);
        [
            (width - edges[0] - edges[2] - edges[4]).max(0.0),
            (height - edges[1] - edges[3] - edges[5]).max(0.0),
        ]
    }

    fn scroll(&self, index: u32) -> [f32; 2] {
        let client = self.client(index);
        content_extent_for(self.state.scroll_view(), index, client)
    }
}

/// Whether `attribute` of the element at `index` is what the page says.
fn check_value(boxes: &Boxes<'_>, index: u32, attribute: &str, expected: &str) -> Option<String> {
    let [.., width, height] = boxes.border_box(index);
    let actual = match attribute {
        "data-expected-width" | "data-expected-bounding-client-rect-width" => width,
        "data-expected-height" | "data-expected-bounding-client-rect-height" => height,
        "data-offset-x" => boxes.offset(index)[0],
        "data-offset-y" => boxes.offset(index)[1],
        "data-total-x" => boxes.offset(index)[0] + boxes.edges(index)[0],
        "data-total-y" => boxes.offset(index)[1] + boxes.edges(index)[1],
        "data-expected-client-width" => boxes.client(index)[0],
        "data-expected-client-height" => boxes.client(index)[1],
        "data-expected-scroll-width" => boxes.scroll(index)[0],
        "data-expected-scroll-height" => boxes.scroll(index)[1],
        _ => return Some(format!("{attribute} is not an attribute the check reads")),
    };
    let wanted: f32 = expected.trim().parse().ok()?;
    ((actual - wanted).abs() >= TOLERANCE || actual.is_nan()).then(|| actual.to_string())
}

/// The elements `checkLayout(selector)` checks the attributes of: each match's
/// parent alone, then each match and everything under it.
fn checked_elements(state: &MountedUIInstance, selector: &str) -> Result<Vec<u32>, String> {
    let selectors = acacia_ui_style::parse_selector_list(selector)
        .map_err(|error| format!("the selector {selector} does not parse: {error:?}"))?;
    let dom = state.dom();
    let mut checked = Vec::new();
    for index in elements_in_order(state) {
        if !selectors.iter().any(|candidate| candidate.matches(dom, index)) {
            continue;
        }
        if let Some(parent) = dom.nodes[index as usize].parent {
            checked.push(parent);
        }
        let mut stack = vec![index];
        while let Some(at) = stack.pop() {
            checked.push(at);
            stack.extend(dom.nodes[at as usize].children.iter().rev().copied());
        }
    }
    Ok(checked)
}

/// What is wrong with the page at `path`: the values its elements are not
/// laid out at, or why it cannot be checked.
fn check_page(path: &Path) -> Result<Vec<Mismatch>, String> {
    let source = std::fs::read_to_string(path).map_err(|error| error.to_string())?;
    let prepared = prepare(path, &source)?;
    if prepared.selectors.is_empty() {
        return Err("the page calls checkLayout nowhere".to_owned());
    }
    let manifest = acacia_ui_compiler::assemble_authoring_manifest(&[]).map_err(|error| format!("{error:?}"))?;
    let document = acacia_ui_compiler::compile_ui_document(&path.display().to_string(), &prepared.markup, &manifest)
        .map_err(|errors| format!("the page does not compile:\n{errors}"))?;
    let (world, entity) = mount_document(
        &document,
        VIEWPORT[0],
        VIEWPORT[1],
        1.0,
        crate::canvas::RenderMode::ScreenSpaceOverlay,
        fonts(),
    );
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).ok_or("the page did not mount")?;
    let boxes = Boxes { state };

    let mut mismatches = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut read = 0;
    for selector in &prepared.selectors {
        for index in checked_elements(state, selector)? {
            let node = &state.dom().nodes[index as usize];
            for (name, value) in &node.attributes {
                if !name.starts_with("data-expected-")
                    && !name.starts_with("data-offset-")
                    && !name.starts_with("data-total-")
                {
                    continue;
                }
                if !seen.insert((index, name.clone())) {
                    continue;
                }
                read += 1;
                if let Some(actual) = check_value(&boxes, index, name, value) {
                    mismatches.push(Mismatch {
                        element: describe(state, index),
                        attribute: name.clone(),
                        expected: value.clone(),
                        actual,
                    });
                }
            }
        }
    }
    if read == 0 {
        return Err("no element the page checks has an expected value".to_owned());
    }
    Ok(mismatches)
}

/// What a failing page reports: where, what it expected and what it got.
fn report(path: &Path, result: Result<Vec<Mismatch>, String>) -> Option<String> {
    let name = path.strip_prefix(check_root()).unwrap_or(path).display();
    match result {
        Err(reason) => Some(format!("{name}: {reason}")),
        Ok(mismatches) if mismatches.is_empty() => None,
        Ok(mismatches) => {
            let lines: Vec<String> = mismatches
                .iter()
                .map(|m| {
                    format!(
                        "  {} {}: expected {}, laid out at {}",
                        m.element, m.attribute, m.expected, m.actual
                    )
                })
                .collect();
            Some(format!("{name}:\n{}", lines.join("\n")))
        }
    }
}

/// The pages come from one pinned commit of the Web Platform Tests, kept with
/// their license and the Ahem font.
#[test]
fn the_pages_name_their_source() {
    let wpt = check_root().join("wpt");
    let commit = std::fs::read_to_string(wpt.join("COMMIT")).expect("the pinned commit is kept with the pages");
    let commit = commit.trim();
    assert!(
        commit.len() == 40 && commit.chars().all(|c| c.is_ascii_hexdigit()),
        "COMMIT holds one 40-digit commit id, not {commit:?}"
    );
    assert!(wpt.join("LICENSE.md").is_file(), "the license is kept with the pages");
    assert!(wpt.join("fonts/Ahem.ttf").is_file(), "Ahem is kept with the pages");
}

/// Every page lays out as the specs and the page say.
#[test]
fn every_page_lays_out_as_it_says() {
    let pages = pages_under(&check_root());
    assert!(!pages.is_empty(), "there are pages to check");
    let failures: Vec<String> = pages.iter().filter_map(|path| report(path, check_page(path))).collect();
    assert!(
        failures.is_empty(),
        "{} of {} pages are laid out against the page:\n{}",
        failures.len(),
        pages.len(),
        failures.join("\n")
    );
}
