//! What the engine's own document surface offers an author.
//!
//! This is the core half of the authoring inventory: the elements every
//! project can write without selecting a package, the attributes the engine
//! reads, and the binding slots the compiler understands. Optional packages
//! add their own fragments; the compiler merges them into one manifest.

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UIAuthoringEntryKind, UIAuthoringFragment};

use crate::node_document::binding_attributes;

/// The owner key every core entry is filed under.
pub const CORE_AUTHORING_OWNER: &str = "acacia-ui-core";

/// The version of the core authoring schema.
pub const CORE_AUTHORING_SCHEMA_VERSION: u32 = 0;

/// Coverage owner of the document structure surface.
const STRUCTURE_SCENARIO: &str = "ui_document_structure";

/// Coverage owner of the text surface.
const TEXT_SCENARIO: &str = "ui_document_text";

/// Coverage owner of the image surface.
const IMAGE_SCENARIO: &str = "ui_document_images";

/// Coverage owner of the interactive control surface.
const CONTROL_SCENARIO: &str = "ui_controls";

/// Coverage owner of the semantic action surface.
const ACTION_SCENARIO: &str = "ui_actions";

/// Scenarios showing active device/scheme action prompts (`<kbd acacia-input-action>`).
const INPUT_PROMPT_SCENARIO: &str = "ui_input_prompt";

/// Coverage owner of the binding surface.
const BINDING_SCENARIO: &str = "ui_bindings";

/// Coverage owner of the popup surface.
const POPUP_SCENARIO: &str = "ui_popups";

/// Coverage owner of the accessibility surface.
const ACCESSIBILITY_SCENARIO: &str = "ui_accessibility";

/// Coverage owner of the keyboard focus surface.
const FOCUS_SCENARIO: &str = "ui_focus";

/// Coverage owner of the component surface.
const COMPONENT_SCENARIO: &str = "ui_components";

/// Coverage owner of the slot surface.
const SLOT_SCENARIO: &str = "ui_slots";

/// Coverage owner of the collection projection surface.
const COLLECTION_SCENARIO: &str = "ui_collections";

/// Elements the compiler reads as document structure rather than mounting.
const DOCUMENT_ELEMENTS: &[&str] = &["html", "head", "body", "style", "link", "meta", "title"];

/// Elements that mount as boxes.
const BOX_ELEMENTS: &[&str] = &[
    "div",
    "span",
    "section",
    "header",
    "footer",
    "nav",
    "main",
    "aside",
    "article",
    "h4",
    "h5",
    "h6",
    "ul",
    "ol",
    "li",
    "dl",
    "dt",
    "dd",
    "blockquote",
    "address",
    "pre",
    "form",
    "fieldset",
    "legend",
    "figure",
    "figcaption",
    "hgroup",
    "search",
    "hr",
    "menu",
];

/// Elements that mount as boxes and carry authored text.
const TEXT_ELEMENTS: &[&str] = &[
    "label", "p", "h1", "h2", "h3", "a", "b", "strong", "i", "em", "u", "s", "small", "code", "sub", "sup", "br",
    "wbr", "abbr", "bdi", "bdo", "cite", "data", "del", "dfn", "ins", "mark", "q", "samp", "time", "var",
];

/// Elements the control surface owns: the ones the native input path drives,
/// the group a set of radios answers as, and the bar that reports progress
/// without taking any input at all.
const CONTROL_ELEMENTS: &[&str] = &[
    "button",
    "input",
    "textarea",
    "progress",
    "meter",
    "output",
    "select",
    "optgroup",
    "option",
    "selectedcontent",
    "acacia-tabs",
    "acacia-tab",
    "acacia-tab-panel",
    "details",
    "summary",
    "acacia-split-view",
];

/// Elements that mount as popups: a subgraph shown somewhere other than where
/// it was written.
const POPUP_ELEMENTS: &[&str] = &["dialog"];

/// Elements the compiler reads as component definitions and instances.
///
/// None of these mount. A definition is expanded away at compile time, so a
/// runtime never learns that a component was written.
const COMPONENT_ELEMENTS: &[&str] = &["acacia-component", "acacia-param"];

/// Elements the compiler reads as slot declarations.
///
/// Neither mounts. A slot is replaced by the content its use site supplied,
/// compiled where the slot stands.
const SLOT_ELEMENTS: &[&str] = &["slot"];

/// Elements the compiler reads as item-template definitions.
///
/// A template does not mount either. It is compiled once, as a subgraph
/// nothing in the document reaches, and a mounted instance copies it for each
/// record a collection holds.
const TEMPLATE_ELEMENTS: &[&str] = &["template"];

/// Elements HTML closes at their own tag.
///
/// An author writes no closing tag for these and they hold nothing. It is the
/// shape the compiler's own parse applies, stated once here so every reader of
/// authored bytes asks the engine what a tag does with a closing tag instead
/// of keeping an HTML table of its own.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr",
];

/// Attributes every element accepts.
const STRUCTURE_ATTRIBUTES: &[&str] = &[
    "id",
    "class",
    "style",
    "hidden",
    "inert",
    "dir",
    "lang",
    "title",
    "acacia-id",
];

/// Attributes the document elements read.
const DOCUMENT_ATTRIBUTES: &[&str] = &["rel", "href"];

/// Attributes the image surface reads.
const IMAGE_ATTRIBUTES: &[&str] = &["src", "alt"];

/// Authored element displaying an active input control name and glyph when it carries `acacia-input-action`.
const INPUT_PROMPT_ELEMENTS: &[&str] = &["kbd"];

/// Attributes the input prompt `<kbd>` element reads.
const INPUT_PROMPT_ATTRIBUTES: &[&str] = &["acacia-input-action", "acacia-input-scheme"];

/// Attributes the semantic action surface reads: the command a press stands
/// for, the keys that stand for it as well, the kind a drag source carries,
/// and the kinds a drop target accepts.
const ACTION_ATTRIBUTES: &[&str] = &[
    "command",
    "commandfor",
    "aria-keyshortcuts",
    "acacia-drag",
    "acacia-drop",
];

/// The attribute binding numeric slots or item fields to inline custom
/// properties declared in the same element's `style` attribute.
pub const BIND_STYLE_ATTRIBUTE: &str = "acacia-bind-style";

/// Attributes the control surface reads.
const CONTROL_ATTRIBUTES: &[&str] = &[
    "name",
    "form",
    "type",
    "value",
    "checked",
    "selected",
    "multiple",
    "label",
    "for",
    "disabled",
    "readonly",
    "placeholder",
    "maxlength",
    "size",
    "cols",
    "rows",
    "min",
    "max",
    "step",
    "aria-orientation",
    "inputmode",
    "alpha",
    "colorspace",
    "accept",
    SELECTION_MODE_ATTRIBUTE,
];

/// Attributes the popup manager reads: popover mode, interest invoker, light
/// and escape dismissal policy, authored context-menu link, anchor arrow
/// marker, and whether the popup is up at all.
///
/// `open` is the popup's state rather than a request: the manager writes it
/// when a gesture or a command opens or closes one, and an author or a script
/// that writes it opens or closes the popup by saying so.
const POPUP_ATTRIBUTES: &[&str] = &["popover", "interestfor", "closedby", "acacia-contextmenu", "open"];

/// Attributes the semantic tree reads: what an element is called, what it is,
/// what more there is to say about it, and what it holds. Each one names the
/// derived fact it replaces, so an author states a meaning the engine cannot
/// derive rather than repeating one it can.
const ACCESSIBILITY_ATTRIBUTES: &[&str] = &[
    "role",
    "aria-label",
    "aria-description",
    "aria-valuetext",
    "aria-expanded",
    "aria-selected",
    "aria-checked",
    "aria-disabled",
    "aria-hidden",
];

/// Attributes the focus model reads: whether a natively focusable element refuses
/// focus (`acacia-focusable="false"`), its tab order (`tabindex`), a scope's
/// initial focus (`autofocus`), which subtrees are scopes (`acacia-focus-scope`),
/// which keys a focused element claims (`acacia-key-claims`), and on-screen
/// keyboard buttons (`acacia-osk-key`). A modal scope keeps focus inside itself
/// until it goes away.
const FOCUS_ATTRIBUTES: &[&str] = &[
    "tabindex",
    "autofocus",
    "acacia-focusable",
    "acacia-focus-scope",
    "acacia-key-claims",
    "acacia-osk-key",
];

/// Attributes the component surface reads.
const COMPONENT_ATTRIBUTES: &[&str] = &["default"];

/// Attributes the slot surface reads.
const SLOT_ATTRIBUTES: &[&str] = &["slot"];

/// Attributes the collection projection surface reads: the collection an
/// element repeats, the template it repeats, and the key that names each
/// repetition. The key stands on the template's own root because it identifies
/// one record, not the element the records are projected into. The table
/// attributes give a cell's spans and a header's `scope`.
const COLLECTION_ATTRIBUTES: &[&str] = &[
    "acacia-items",
    "acacia-item-template",
    "acacia-item-key",
    "acacia-overscan",
    "acacia-field",
    "acacia-sortable",
    "colspan",
    "rowspan",
    "span",
    "scope",
];

/// What the engine does with an authored element.
///
/// An author writes three kinds of element and the difference is not a matter
/// of taste: the document's own frame carries the file rather than any
/// content, a compiler definition is read and expanded away, and everything
/// else mounts. Stating it beside the lists that declare those elements keeps
/// every reader -- the compiler, the importer, the editor -- asking one place
/// what an element is instead of keeping a tag table of its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UIAuthoredElementRole {
    /// The document's own frame: read for structure and stylesheets, never
    /// mounted, and never given an authoring identity.
    Document,
    /// A compiler definition: expanded away before a runtime sees it.
    Definition,
    /// An element that mounts.
    Mounted,
}

/// What `tag` is to the engine.
///
/// An element no fragment declares is still described as mounting: whether it
/// exists at all is the manifest's answer, not this one.
pub fn authored_element_role(tag: &str) -> UIAuthoredElementRole {
    let lowered = tag.to_ascii_lowercase();
    let name = lowered.as_str();
    if DOCUMENT_ELEMENTS.contains(&name) {
        return UIAuthoredElementRole::Document;
    }
    if COMPONENT_ELEMENTS.contains(&name) || SLOT_ELEMENTS.contains(&name) || TEMPLATE_ELEMENTS.contains(&name) {
        return UIAuthoredElementRole::Definition;
    }
    UIAuthoredElementRole::Mounted
}

/// Whether HTML closes `tag` at its own tag.
///
/// A void element holds nothing and is written without a closing tag, so a
/// reader walking authored bytes must stop it where it opens rather than wait
/// for a close that never comes.
pub fn authored_element_is_void(tag: &str) -> bool {
    VOID_ELEMENTS.contains(&tag.to_ascii_lowercase().as_str())
}

/// Elements that mount as replaced media, SVG graphics, or canvas surfaces.
const MEDIA_AND_GRAPHICS_ELEMENTS: &[&str] = &["img", "svg", "path", "circle", "line", "rect", "canvas"];

/// Elements that mount as collection views or HTML tables.
const COLLECTION_AND_TABLE_ELEMENTS: &[&str] = &[
    "acacia-list-view",
    "acacia-tree-view",
    "table",
    "caption",
    "thead",
    "tbody",
    "tfoot",
    "tr",
    "th",
    "td",
    "colgroup",
    "col",
];

/// Whether `tag` names a known mountable core HTML or Acacia UI element.
///
/// Document-frame tags (`html`, `head`, `body`, `style`, `link`, `meta`, `title`)
/// and compile-time definitions (`acacia-component`, `acacia-param`, `slot`,
/// `template`) return `false` so dynamic `createElement` refuses non-mountable
/// and unknown elements alike.
pub fn is_known_core_element(tag: &str) -> bool {
    let lowered = tag.to_ascii_lowercase();
    let name = lowered.as_str();
    BOX_ELEMENTS.contains(&name)
        || TEXT_ELEMENTS.contains(&name)
        || MEDIA_AND_GRAPHICS_ELEMENTS.contains(&name)
        || CONTROL_ELEMENTS.contains(&name)
        || INPUT_PROMPT_ELEMENTS.contains(&name)
        || POPUP_ELEMENTS.contains(&name)
        || COLLECTION_AND_TABLE_ELEMENTS.contains(&name)
}

/// Every element and attribute the engine itself implements.
///
/// # Panics
///
/// Panics when a name here is not a valid descriptor key, which would mean an
/// entry could never be addressed by identity.
pub fn core_authoring_fragment() -> UIAuthoringFragment {
    let owner = DescriptorKey::new(CORE_AUTHORING_OWNER).expect("core owner key");
    let mut fragment = UIAuthoringFragment::new(owner, CORE_AUTHORING_SCHEMA_VERSION);
    let elements = [
        (DOCUMENT_ELEMENTS, STRUCTURE_SCENARIO),
        (BOX_ELEMENTS, STRUCTURE_SCENARIO),
        (TEXT_ELEMENTS, TEXT_SCENARIO),
        (&["img"][..], IMAGE_SCENARIO),
        (&["svg", "path", "circle", "line", "rect"][..], IMAGE_SCENARIO),
        (&["canvas"][..], IMAGE_SCENARIO),
        (CONTROL_ELEMENTS, CONTROL_SCENARIO),
        (INPUT_PROMPT_ELEMENTS, INPUT_PROMPT_SCENARIO),
        (POPUP_ELEMENTS, POPUP_SCENARIO),
        (COMPONENT_ELEMENTS, COMPONENT_SCENARIO),
        (SLOT_ELEMENTS, SLOT_SCENARIO),
        (TEMPLATE_ELEMENTS, COLLECTION_SCENARIO),
        (
            &[
                "acacia-list-view",
                "acacia-tree-view",
                "table",
                "caption",
                "thead",
                "tbody",
                "tfoot",
                "tr",
                "th",
                "td",
                "colgroup",
                "col",
            ][..],
            COLLECTION_SCENARIO,
        ),
    ];
    for (names, scenario) in elements {
        fragment = entries(fragment, UIAuthoringEntryKind::Element, names, scenario);
    }
    let attributes = [
        (STRUCTURE_ATTRIBUTES, STRUCTURE_SCENARIO),
        (DOCUMENT_ATTRIBUTES, STRUCTURE_SCENARIO),
        (IMAGE_ATTRIBUTES, IMAGE_SCENARIO),
        (
            &[
                "d",
                "stroke-width",
                "stroke-linecap",
                "stroke-linejoin",
                "fill",
                "stroke",
                "viewBox",
                "cx",
                "cy",
                "r",
                "x1",
                "y1",
                "x2",
                "y2",
                "x",
                "y",
                "width",
                "height",
                "rx",
            ][..],
            IMAGE_SCENARIO,
        ),
        (CONTROL_ATTRIBUTES, CONTROL_SCENARIO),
        (INPUT_PROMPT_ATTRIBUTES, INPUT_PROMPT_SCENARIO),
        (ACTION_ATTRIBUTES, ACTION_SCENARIO),
        (POPUP_ATTRIBUTES, POPUP_SCENARIO),
        (ACCESSIBILITY_ATTRIBUTES, ACCESSIBILITY_SCENARIO),
        (FOCUS_ATTRIBUTES, FOCUS_SCENARIO),
        (COMPONENT_ATTRIBUTES, COMPONENT_SCENARIO),
        (SLOT_ATTRIBUTES, SLOT_SCENARIO),
        (COLLECTION_ATTRIBUTES, COLLECTION_SCENARIO),
    ];
    for (names, scenario) in attributes {
        fragment = entries(fragment, UIAuthoringEntryKind::Attribute, names, scenario);
    }
    for (_, attribute) in binding_attributes() {
        fragment = fragment
            .core_entry(UIAuthoringEntryKind::Attribute, attribute, BINDING_SCENARIO)
            .expect("binding attribute names are descriptor keys");
    }
    fragment = fragment
        .core_entry(UIAuthoringEntryKind::Attribute, BIND_STYLE_ATTRIBUTE, BINDING_SCENARIO)
        .expect("binding attribute names are descriptor keys");
    fragment
}

/// Whether `name` is author data: any `data-` attribute with a non-empty name.
///
/// The engine reads nothing from author data, so no fragment declares it and
/// the compiler keeps it for the stylesheet rather than refusing it.
pub fn is_author_data_attribute(name: &str) -> bool {
    name.strip_prefix("data-").is_some_and(|rest| !rest.is_empty())
}

fn entries(
    fragment: UIAuthoringFragment,
    kind: UIAuthoringEntryKind,
    names: &[&str],
    scenario: &str,
) -> UIAuthoringFragment {
    let mut fragment = fragment;
    for name in names {
        fragment = fragment
            .core_entry(kind, *name, scenario)
            .expect("core authoring names are descriptor keys");
    }
    fragment
}

#[cfg(test)]
#[path = "tests/authoring/mod.rs"]
mod tests;
