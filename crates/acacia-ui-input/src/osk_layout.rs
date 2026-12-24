//! Programmatic `NodeAsset` construction for the built-in modal on-screen
//! keyboard layouts, requiring no HTML parser or compiler in the player.

use acacia_input_core::raw::TextInputPurpose;
use acacia_node::NodeAsset;
use acacia_ui_api::merge_authoring_fragments;
use acacia_ui_core::node_document::{
    UI_NODE_NAMESPACE, UIElementNode, UINode, UINodeDocument, UINodeKind, UISourceLocation, UIStyleEntry,
};
use uuid::Uuid;

const OSK_STYLE: &str = r#"
#osk-backdrop { width: 100%; height: 100%; display: flex; flex-direction: column; justify-content: flex-end; }
#osk-panel {
    width: 100%; height: 220px; display: flex; flex-direction: column;
    padding: 10px; gap: 6px; background-color: #1b202b;
}
#osk-preview { height: 30px; padding: 4px 8px; background-color: #11151d; display: flex; align-items: center; }
#osk-draft { font-size: 16px; color: #f4f7fb; }
.osk-row { display: flex; flex-direction: row; gap: 6px; height: 34px; width: 100%; }
.osk-key { flex-grow: 1; height: 34px; background-color: #2c3445; color: #f4f7fb; font-size: 14px; }
.osk-key:focus { background-color: #4f7cff; }
"#;

#[derive(Clone)]
struct KeySpec<'a> {
    action: &'a str,
    label: &'a str,
}

const fn char_key(label: &str) -> KeySpec<'_> {
    KeySpec { action: label, label }
}

const fn ctrl_key<'a>(action: &'a str, label: &'a str) -> KeySpec<'a> {
    KeySpec { action, label }
}

fn row_specs(specs: &[KeySpec<'_>], is_chars: bool) -> Vec<(String, String)> {
    specs
        .iter()
        .map(|spec| {
            let key = if is_chars
                && !matches!(
                    spec.action,
                    "shift" | "symbols" | "space" | "backspace" | "done" | "cancel"
                ) {
                format!("char:{}", spec.action)
            } else {
                spec.action.to_owned()
            };
            (key, spec.label.to_owned())
        })
        .collect()
}

/// Build the `NodeAsset` for the modal OSK matching `purpose`.
pub(crate) fn document_for_purpose(purpose: TextInputPurpose) -> NodeAsset {
    let qwerty_r0 = ["q", "w", "e", "r", "t", "y", "u", "i", "o", "p"].map(char_key);
    let qwerty_r1 = ["a", "s", "d", "f", "g", "h", "j", "k", "l"].map(char_key);
    let bottom = [
        ctrl_key("symbols", "123"),
        ctrl_key("space", "Space"),
        ctrl_key("backspace", "Del"),
        ctrl_key("done", "Done"),
        ctrl_key("cancel", "Cancel"),
    ];
    let (name, rows) = match purpose {
        TextInputPurpose::Number => (
            "osk_number",
            vec![
                row_specs(&["1", "2", "3", "4", "5"].map(char_key), true),
                row_specs(&["6", "7", "8", "9", "0"].map(char_key), true),
                row_specs(
                    &[
                        ctrl_key("backspace", "Del"),
                        ctrl_key("done", "Done"),
                        ctrl_key("cancel", "Cancel"),
                    ],
                    false,
                ),
            ],
        ),
        TextInputPurpose::Decimal => (
            "osk_decimal",
            vec![
                row_specs(&["1", "2", "3", "4", "5"].map(char_key), true),
                row_specs(&["6", "7", "8", "9", "0"].map(char_key), true),
                row_specs(
                    &[
                        char_key("."),
                        char_key("-"),
                        ctrl_key("backspace", "Del"),
                        ctrl_key("done", "Done"),
                        ctrl_key("cancel", "Cancel"),
                    ],
                    true,
                ),
            ],
        ),
        TextInputPurpose::Phone => (
            "osk_phone",
            vec![
                row_specs(&["1", "2", "3", "+"].map(char_key), true),
                row_specs(&["4", "5", "6", "-"].map(char_key), true),
                row_specs(&["7", "8", "9", "*"].map(char_key), true),
                row_specs(
                    &[
                        char_key("0"),
                        char_key("#"),
                        ctrl_key("backspace", "Del"),
                        ctrl_key("done", "Done"),
                        ctrl_key("cancel", "Cancel"),
                    ],
                    true,
                ),
            ],
        ),
        TextInputPurpose::Email => (
            "osk_email",
            vec![
                row_specs(&qwerty_r0, true),
                row_specs(&[qwerty_r1.as_slice(), &[char_key("@")]].concat(), true),
                row_specs(
                    &[
                        &[ctrl_key("shift", "Shift")],
                        ["z", "x", "c", "v", "b", "n", "m", ".", "_"].map(char_key).as_slice(),
                    ]
                    .concat(),
                    true,
                ),
                row_specs(&bottom, false),
            ],
        ),
        TextInputPurpose::Url => (
            "osk_url",
            vec![
                row_specs(&qwerty_r0, true),
                row_specs(&[qwerty_r1.as_slice(), &[char_key("/")]].concat(), true),
                row_specs(
                    &[
                        &[ctrl_key("shift", "Shift")],
                        ["z", "x", "c", "v", "b", "n", "m", ".", ":"].map(char_key).as_slice(),
                    ]
                    .concat(),
                    true,
                ),
                row_specs(&bottom, false),
            ],
        ),
        TextInputPurpose::Text | TextInputPurpose::Password | TextInputPurpose::Search => (
            "osk_text",
            vec![
                row_specs(&qwerty_r0, true),
                row_specs(&[qwerty_r1.as_slice(), &[char_key("-")]].concat(), true),
                row_specs(
                    &[
                        &[ctrl_key("shift", "Shift")],
                        ["z", "x", "c", "v", "b", "n", "m", "."].map(char_key).as_slice(),
                    ]
                    .concat(),
                    true,
                ),
                row_specs(&bottom, false),
            ],
        ),
    };
    build_osk_asset(name, &rows)
}

fn build_osk_asset(name: &str, rows: &[Vec<(String, String)>]) -> NodeAsset {
    let mut nodes: Vec<UINode> = Vec::new();
    let doc_name = format!("builtin://osk/{name}.html");
    let loc = UISourceLocation {
        document: doc_name.clone(),
        line: 1,
    };
    let next_id = |nodes: &[UINode]| {
        let seq = nodes.len();
        Uuid::new_v5(&UI_NODE_NAMESPACE, format!("{doc_name}:node:{seq}").as_bytes())
    };
    let push_el = |nodes: &mut Vec<UINode>, parent: Option<Uuid>, el: UIElementNode| -> Uuid {
        let id = next_id(nodes);
        nodes.push(UINode {
            id,
            parent,
            instance: None,
            source: loc.clone(),
            kind: UINodeKind::Element(el),
        });
        if let Some(parent_id) = parent
            && let Some(UINodeKind::Element(parent_el)) =
                nodes.iter_mut().find(|n| n.id == parent_id).map(|n| &mut n.kind)
        {
            parent_el.children.push(id);
        }
        id
    };
    let push_text = |nodes: &mut Vec<UINode>, parent: Uuid, text: String| -> Uuid {
        let id = next_id(nodes);
        nodes.push(UINode {
            id,
            parent: Some(parent),
            instance: None,
            source: loc.clone(),
            kind: UINodeKind::Text(text),
        });
        if let Some(UINodeKind::Element(parent_el)) = nodes.iter_mut().find(|n| n.id == parent).map(|n| &mut n.kind) {
            parent_el.children.push(id);
        }
        id
    };
    let empty_el = |tag: &str| UIElementNode {
        tag: tag.to_owned(),
        dom_id: None,
        classes: Vec::new(),
        local_id: None,
        attributes: Vec::new(),
        inline_style_css: None,
        is_select_picker: false,
        children: Vec::new(),
    };

    let html = push_el(&mut nodes, None, empty_el("html"));
    let body = push_el(&mut nodes, Some(html), empty_el("body"));
    let backdrop = push_el(
        &mut nodes,
        Some(body),
        UIElementNode {
            dom_id: Some("osk-backdrop".to_owned()),
            ..empty_el("div")
        },
    );
    let panel = push_el(
        &mut nodes,
        Some(backdrop),
        UIElementNode {
            dom_id: Some("osk-panel".to_owned()),
            attributes: vec![("acacia-focus-scope".to_owned(), "modal".to_owned())],
            ..empty_el("div")
        },
    );
    let preview = push_el(
        &mut nodes,
        Some(panel),
        UIElementNode {
            dom_id: Some("osk-preview".to_owned()),
            ..empty_el("div")
        },
    );
    let draft = push_el(
        &mut nodes,
        Some(preview),
        UIElementNode {
            dom_id: Some("osk-draft".to_owned()),
            ..empty_el("p")
        },
    );
    push_text(&mut nodes, draft, " ".to_owned());

    for (r, row) in rows.iter().enumerate() {
        let row_div = push_el(
            &mut nodes,
            Some(panel),
            UIElementNode {
                classes: vec!["osk-row".to_owned()],
                ..empty_el("div")
            },
        );
        for (c, (key_attr, label)) in row.iter().enumerate() {
            let id = format!("osk-r{r}-c{c}");
            let left_c = c.saturating_sub(1);
            let right_c = (c + 1).min(row.len() - 1);
            let up_r = r.saturating_sub(1);
            let down_r = (r + 1).min(rows.len() - 1);
            let up_c = c.min(rows[up_r].len() - 1);
            let down_c = c.min(rows[down_r].len() - 1);
            let mut attributes = vec![("acacia-osk-key".to_owned(), key_attr.clone())];
            if r == 0 && c == 0 {
                attributes.push(("autofocus".to_owned(), String::new()));
            }
            let nav = format!(
                "nav-left: #osk-r{r}-c{left_c}; nav-right: #osk-r{r}-c{right_c}; \
                 nav-up: #osk-r{up_r}-c{up_c}; nav-down: #osk-r{down_r}-c{down_c}"
            );
            let button = push_el(
                &mut nodes,
                Some(row_div),
                UIElementNode {
                    dom_id: Some(id),
                    classes: vec!["osk-key".to_owned()],
                    attributes,
                    inline_style_css: Some(nav),
                    ..empty_el("button")
                },
            );
            push_text(&mut nodes, button, label.clone());
        }
    }

    let document = UINodeDocument {
        root: html,
        nodes,
        instances: Vec::new(),
        styles: vec![UIStyleEntry::Inline(OSK_STYLE.to_owned())],
        binding_slots: Vec::new(),
        bindings: Vec::new(),
        item_templates: Vec::new(),
        item_bindings: Vec::new(),
        collection_views: Vec::new(),
        tables: Vec::new(),
        collection_fields: Vec::new(),
        packages: Vec::new(),
        package_elements: Vec::new(),
        manifest_digest: merge_authoring_fragments(&[acacia_ui_core::core_authoring_fragment()])
            .expect("core authoring manifest")
            .digest(),
        source_document: doc_name,
    };
    document.to_node_asset().expect("OSK UI node asset validates")
}
