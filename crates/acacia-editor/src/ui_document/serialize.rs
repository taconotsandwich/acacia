use super::UiDocumentElement;

/// Render a single authored element (and any children) as freshly indented
/// markup.
///
/// This is the serializer's only remaining job: producing the markup for a
/// *new* element that a surgical splice
/// ([`super::html_spans::insert_element`]) then places into an existing
/// document. Editing an existing element never routes through here — those
/// paths splice the original bytes in place so formatting, comments, doctype,
/// and untouched `<style>` blocks survive verbatim.
pub fn render_ui_element(element: &UiDocumentElement) -> String {
    let mut out = String::new();
    write_element(element, 0, &mut out);
    out
}

fn write_element(element: &UiDocumentElement, depth: usize, out: &mut String) {
    let indent = "  ".repeat(depth);
    out.push_str(&indent);
    out.push('<');
    out.push_str(&element.tag);
    for (key, value) in &element.attrs {
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        out.push_str(&escape_xml(value));
        out.push('"');
    }
    if element.children.is_empty() && element.text.is_empty() {
        out.push_str("></");
        out.push_str(&element.tag);
        out.push_str(">\n");
        return;
    }
    out.push('>');
    if !element.text.is_empty() {
        out.push_str(&escape_xml(&element.text));
    }
    if !element.children.is_empty() {
        out.push('\n');
        for child in &element.children {
            write_element(child, depth + 1, out);
        }
        out.push_str(&indent);
    }
    out.push_str("</");
    out.push_str(&element.tag);
    out.push_str(">\n");
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub(in crate::ui_document) fn escape_attr(value: &str) -> String {
    escape_xml(value)
}
