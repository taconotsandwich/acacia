//! What the engine's own document surface offers an author.
//!
//! This is the core half of the authoring inventory: the elements every
//! project can write without selecting a package, the attributes the engine
//! reads, and the binding slots the compiler understands. Optional packages
//! add their own fragments; the compiler merges them into one manifest.

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::{UiAuthoringEntryKind, UiAuthoringFragment, SELECTION_MODE_ATTRIBUTE};

use crate::compiled::CompiledBindingTarget;

/// The owner key every core entry is filed under.
pub const CORE_AUTHORING_OWNER: &str = "acacia-ui-core";

/// The version of the core authoring schema.
pub const CORE_AUTHORING_SCHEMA_VERSION: u32 = 1;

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
const DOCUMENT_ELEMENTS: &[&str] = &["html", "head", "body", "style", "link"];

/// Elements that mount as boxes.
const BOX_ELEMENTS: &[&str] = &[
    "div", "span", "panel", "section", "header", "footer", "nav", "main", "aside", "article",
];

/// Elements that mount as boxes and carry authored text.
const TEXT_ELEMENTS: &[&str] = &["label", "p", "h1", "h2", "h3", "strong", "em"];

/// Elements the control surface owns: the ones the native input path drives,
/// the group a set of radios answers as, and the bar that reports progress
/// without taking any input at all.
const CONTROL_ELEMENTS: &[&str] = &[
    "button",
    "input",
    "textarea",
    "toggle",
    "slider",
    "radio",
    "radio-group",
    "progress",
    "select",
    "option",
    "tabs",
    "tab",
    "foldout",
    "split-view",
];

/// Elements that mount as popups: a subgraph shown somewhere other than where
/// it was written. The three are one manager told different things -- what a
/// tooltip, a context menu and a dialog own while they are up, and what closes
/// them, are the same three answers with different defaults -- so they are
/// declared together and there is no fourth kind to add for the next widget
/// that hovers over the document.
const POPUP_ELEMENTS: &[&str] = &["tooltip", "context-menu", "dialog"];

/// Elements the compiler reads as component definitions and instances.
///
/// None of these mount. A definition is expanded away at compile time, so a
/// runtime never learns that a component was written.
const COMPONENT_ELEMENTS: &[&str] = &["ui-component", "ui-param", "ui-use"];

/// Elements the compiler reads as slot declarations and projected content.
///
/// Neither mounts. A slot is replaced by the content its use site supplied,
/// compiled where the slot stands.
const SLOT_ELEMENTS: &[&str] = &["ui-slot", "ui-fill"];

/// Elements the compiler reads as item-template definitions.
///
/// A template does not mount either. It is compiled once, as a subgraph
/// nothing in the document reaches, and a mounted instance copies it for each
/// record a collection holds.
const TEMPLATE_ELEMENTS: &[&str] = &["ui-template"];

/// Elements HTML closes at their own tag.
///
/// An author writes no closing tag for these and they hold nothing. It is the
/// shape the compiler's own parse applies, stated once here so every reader of
/// authored bytes asks the engine what a tag does with a closing tag instead
/// of keeping an HTML table of its own.
const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];

/// Attributes every element accepts.
const STRUCTURE_ATTRIBUTES: &[&str] = &["id", "class", "style", "data-acacia-id"];

/// Attributes the document elements read.
const DOCUMENT_ATTRIBUTES: &[&str] = &["rel", "href"];

/// Attributes the image surface reads.
const IMAGE_ATTRIBUTES: &[&str] = &["src", "alt"];

/// Attributes the semantic action surface reads: the command a press stands
/// for, the keys that stand for it as well, the kind a drag source carries,
/// and the kinds a drop target accepts.
const ACTION_ATTRIBUTES: &[&str] = &["data-action", "data-shortcut", "data-drag", "data-drop"];

/// Attributes the control surface reads.
const CONTROL_ATTRIBUTES: &[&str] = &[
    "name",
    "type",
    "value",
    "checked",
    "selected",
    "multiple",
    "label",
    "disabled",
    "readonly",
    "digits-only",
    "placeholder",
    "min",
    "max",
    "step",
    "indeterminate",
    "expanded",
    "orientation",
    SELECTION_MODE_ATTRIBUTE,
];

/// Attributes the popup manager reads: what a popup opens against and where,
/// what it owns while it is up and what closes it, how long a tooltip waits
/// before it shows, what a context menu is the menu of, and whether the popup
/// is up at all.
///
/// `open` is the popup's state rather than a request: the manager writes it
/// when a gesture or a command opens or closes one, and an author or a script
/// that writes it opens or closes the popup by saying so.
const POPUP_ATTRIBUTES: &[&str] = &[
    "popup-anchor",
    "popup-placement",
    "popup-alignment",
    "popup-offset",
    "modal",
    "dismiss-on-click-away",
    "dismiss-on-escape",
    "tooltip-delay",
    "context-menu-for",
    "open",
];

/// Attributes the semantic tree reads: what an element is called, what it is,
/// what more there is to say about it, and what it holds. Each one names the
/// derived fact it replaces, so an author states a meaning the engine cannot
/// derive rather than repeating one it can.
const ACCESSIBILITY_ATTRIBUTES: &[&str] = &[
    "accessibility-role",
    "accessibility-label",
    "accessibility-description",
    "accessibility-value",
];

/// Attributes the focus model reads: whether an element takes focus at all,
/// where it sits in the authored order, which element a scope starts focus on,
/// and which subtrees are scopes of their own. A scope written `modal` keeps
/// focus inside itself until it goes away. The four directions name where an
/// arrow key goes from an element, replacing what the geometry would answer.
const FOCUS_ATTRIBUTES: &[&str] = &[
    "focusable",
    "tab-index",
    "default-focus",
    "focus-scope",
    "navigation-left",
    "navigation-right",
    "navigation-up",
    "navigation-down",
];

/// Attributes the component surface reads.
const COMPONENT_ATTRIBUTES: &[&str] = &["component", "default"];

/// Attributes the slot surface reads.
const SLOT_ATTRIBUTES: &[&str] = &["slot"];

/// Attributes the collection projection surface reads: the collection an
/// element repeats, the template it repeats, and the key that names each
/// repetition. The key stands on the template's own root because it identifies
/// one record, not the element the records are projected into.
const COLLECTION_ATTRIBUTES: &[&str] = &[
    "data-items",
    "data-item-template",
    "data-item-key",
    "item-height",
    "estimated-item-height",
    "overscan",
    "field",
    "column-width",
    "sortable",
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
pub enum UiAuthoredElementRole {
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
pub fn authored_element_role(tag: &str) -> UiAuthoredElementRole {
    let lowered = tag.to_ascii_lowercase();
    let name = lowered.as_str();
    if DOCUMENT_ELEMENTS.contains(&name) {
        return UiAuthoredElementRole::Document;
    }
    if COMPONENT_ELEMENTS.contains(&name)
        || SLOT_ELEMENTS.contains(&name)
        || TEMPLATE_ELEMENTS.contains(&name)
    {
        return UiAuthoredElementRole::Definition;
    }
    UiAuthoredElementRole::Mounted
}

/// Whether HTML closes `tag` at its own tag.
///
/// A void element holds nothing and is written without a closing tag, so a
/// reader walking authored bytes must stop it where it opens rather than wait
/// for a close that never comes.
pub fn authored_element_is_void(tag: &str) -> bool {
    VOID_ELEMENTS.contains(&tag.to_ascii_lowercase().as_str())
}

/// Every element and attribute the engine itself implements.
///
/// # Panics
///
/// Panics when a name here is not a valid descriptor key, which would mean an
/// entry could never be addressed by identity.
pub fn core_authoring_fragment() -> UiAuthoringFragment {
    let owner = DescriptorKey::new(CORE_AUTHORING_OWNER).expect("core owner key");
    let mut fragment = UiAuthoringFragment::new(owner, CORE_AUTHORING_SCHEMA_VERSION);
    let elements = [
        (DOCUMENT_ELEMENTS, STRUCTURE_SCENARIO),
        (BOX_ELEMENTS, STRUCTURE_SCENARIO),
        (TEXT_ELEMENTS, TEXT_SCENARIO),
        (&["img"][..], IMAGE_SCENARIO),
        (&["vector-path"][..], IMAGE_SCENARIO),
        (CONTROL_ELEMENTS, CONTROL_SCENARIO),
        (POPUP_ELEMENTS, POPUP_SCENARIO),
        (COMPONENT_ELEMENTS, COMPONENT_SCENARIO),
        (SLOT_ELEMENTS, SLOT_SCENARIO),
        (TEMPLATE_ELEMENTS, COLLECTION_SCENARIO),
        (
            &[
                "list-view",
                "tree-view",
                "table-view",
                "table-header",
                "table-column",
                "table-row",
                "table-cell",
            ][..],
            COLLECTION_SCENARIO,
        ),
    ];
    for (names, scenario) in elements {
        fragment = entries(fragment, UiAuthoringEntryKind::Element, names, scenario);
    }
    let attributes = [
        (STRUCTURE_ATTRIBUTES, STRUCTURE_SCENARIO),
        (DOCUMENT_ATTRIBUTES, STRUCTURE_SCENARIO),
        (IMAGE_ATTRIBUTES, IMAGE_SCENARIO),
        (&["d", "stroke-width"][..], IMAGE_SCENARIO),
        (CONTROL_ATTRIBUTES, CONTROL_SCENARIO),
        (ACTION_ATTRIBUTES, ACTION_SCENARIO),
        (POPUP_ATTRIBUTES, POPUP_SCENARIO),
        (ACCESSIBILITY_ATTRIBUTES, ACCESSIBILITY_SCENARIO),
        (FOCUS_ATTRIBUTES, FOCUS_SCENARIO),
        (COMPONENT_ATTRIBUTES, COMPONENT_SCENARIO),
        (SLOT_ATTRIBUTES, SLOT_SCENARIO),
        (COLLECTION_ATTRIBUTES, COLLECTION_SCENARIO),
    ];
    for (names, scenario) in attributes {
        fragment = entries(fragment, UiAuthoringEntryKind::Attribute, names, scenario);
    }
    for target in CompiledBindingTarget::ALL {
        fragment = fragment
            .core_entry(
                UiAuthoringEntryKind::Attribute,
                target.attribute(),
                BINDING_SCENARIO,
            )
            .expect("binding attribute names are descriptor keys");
    }
    fragment
}

fn entries(
    fragment: UiAuthoringFragment,
    kind: UiAuthoringEntryKind,
    names: &[&str],
    scenario: &str,
) -> UiAuthoringFragment {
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
