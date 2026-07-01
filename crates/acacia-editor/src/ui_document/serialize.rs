use super::UiDocumentElement;

pub fn serialize_ui_document(root: &UiDocumentElement) -> String {
    let mut out = String::new();
    write_element(root, 0, &mut out);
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
        if element.tag.eq_ignore_ascii_case("style") && element.text.contains('\n') {
            out.push('\n');
            for line in element.text.lines() {
                if line.trim().is_empty() {
                    continue;
                }
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str(&escape_xml(line.trim()));
                out.push('\n');
            }
            out.push_str(&indent);
        } else {
            out.push_str(&escape_xml(&element.text));
        }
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
