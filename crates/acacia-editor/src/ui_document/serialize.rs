use super::{UiDocumentContent, UiDocumentElement};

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
    write_open_tag(element, out);
    if element.content.is_empty() {
        out.push_str("></");
        out.push_str(&element.tag);
        out.push_str(">\n");
        return;
    }
    out.push('>');
    let has_text = element
        .content
        .iter()
        .any(|content| matches!(content, UiDocumentContent::Text(_)));
    if has_text {
        write_inline_content(&element.content, out);
    } else {
        out.push('\n');
        for content in &element.content {
            if let UiDocumentContent::Element(child) = content {
                write_element(child, depth + 1, out);
            }
        }
        out.push_str(&indent);
    }
    out.push_str("</");
    out.push_str(&element.tag);
    out.push_str(">\n");
}

fn write_open_tag(element: &UiDocumentElement, out: &mut String) {
    out.push('<');
    out.push_str(&element.tag);
    for (key, value) in &element.attrs {
        out.push(' ');
        out.push_str(key);
        out.push_str("=\"");
        out.push_str(&escape_xml(value));
        out.push('"');
    }
}

fn write_inline_element(element: &UiDocumentElement, out: &mut String) {
    write_open_tag(element, out);
    out.push('>');
    write_inline_content(&element.content, out);
    out.push_str("</");
    out.push_str(&element.tag);
    out.push('>');
}

fn write_inline_content(content: &[UiDocumentContent], out: &mut String) {
    for child in content {
        match child {
            UiDocumentContent::Text(text) => out.push_str(&escape_xml(text)),
            UiDocumentContent::Element(element) => write_inline_element(element, out),
        }
    }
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
