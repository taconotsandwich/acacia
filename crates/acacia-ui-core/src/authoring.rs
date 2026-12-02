//! What the engine's own document surface offers an author.
//!
//! This is the core half of the authoring inventory: the elements every
//! project can write without selecting a package, the attributes the engine
//! reads, and the binding slots the compiler understands. Optional packages
//! add their own fragments; the compiler merges them into one manifest.

use acacia_api_desc::DescriptorKey;
use acacia_ui_api::abi::AbiEnum;
use acacia_ui_api::{SELECTION_MODE_ATTRIBUTE, UI_EVENT_TABLE, UiAuthoringEntryKind, UiAuthoringFragment, UiEventId};
use acacia_ui_style::{AUDIO_CUE_SLOTS, AUDIO_CUE_VOLUME_PROPERTY};

use crate::compiled::binding_attributes;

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

/// Scenarios showing active device/scheme action prompts (`<input-prompt>`).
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

/// Coverage owner of the declarative UI audio cue surface.
const AUDIO_CUE_SCENARIO: &str = "ui_audio_cues";

/// Elements the compiler reads as document structure rather than mounting.
const DOCUMENT_ELEMENTS: &[&str] = &["html", "head", "body", "style", "link"];

/// Elements that mount as boxes.
const BOX_ELEMENTS: &[&str] = &[
    "div",
    "span",
    "panel",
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
    "pre",
    "form",
    "fieldset",
    "legend",
    "figure",
    "figcaption",
    "hr",
];

/// Elements that mount as boxes and carry authored text.
const TEXT_ELEMENTS: &[&str] = &[
    "label", "p", "h1", "h2", "h3", "a", "b", "strong", "i", "em", "u", "s", "small", "code", "sub", "sup", "br", "wbr",
];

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
    "optgroup",
    "option",
    "tabs",
    "tab",
    "foldout",
    "details",
    "summary",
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
const SLOT_ELEMENTS: &[&str] = &["ui-slot", "ui-fill", "slot"];

/// Elements the compiler reads as item-template definitions.
///
/// A template does not mount either. It is compiled once, as a subgraph
/// nothing in the document reaches, and a mounted instance copies it for each
/// record a collection holds.
const TEMPLATE_ELEMENTS: &[&str] = &["ui-template", "template"];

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
const STRUCTURE_ATTRIBUTES: &[&str] = &["id", "class", "style", "material", "hidden", "data-acacia-id"];

/// Attributes the document elements read.
const DOCUMENT_ATTRIBUTES: &[&str] = &["rel", "href"];

/// Attributes the image surface reads.
const IMAGE_ATTRIBUTES: &[&str] = &["src", "alt"];

/// Authored element displaying an active input control name and glyph.
const INPUT_PROMPT_ELEMENTS: &[&str] = &["input-prompt"];

/// Attributes the input prompt element reads.
const INPUT_PROMPT_ATTRIBUTES: &[&str] = &["action", "scheme"];

/// Attributes the semantic action surface reads: the command a press stands
/// for, the keys that stand for it as well, the kind a drag source carries,
/// and the kinds a drop target accepts.
const ACTION_ATTRIBUTES: &[&str] = &["data-action", "data-shortcut", "data-drag", "data-drop"];

/// The attribute naming the events an element hears from the elements below
/// it, as a space-separated list of event names.
pub const EVENT_LISTEN_ATTRIBUTE: &str = "data-on";

/// The attribute naming the events that go no further up than the element,
/// as a space-separated list of event names.
pub const EVENT_STOP_ATTRIBUTE: &str = "data-on-stop";

/// Attributes the event walk reads: what an ancestor asks to hear from below,
/// and where an event's way up ends.
const EVENT_ATTRIBUTES: &[&str] = &[EVENT_LISTEN_ATTRIBUTE, EVENT_STOP_ATTRIBUTE];

/// The `data-` families the engine names its own attributes in.
///
/// Every other `data-` name is the author's: the engine reads nothing from it,
/// and a stylesheet selects on it or shows it through `attr()`. A name inside
/// one of these families that no fragment declares is a misspelling of an
/// engine attribute, not author data.
const ENGINE_DATA_FAMILIES: &[&str] = &["data-acacia-", "data-bind-", "data-item-", "data-on-"];

/// Attributes the control surface reads.
const CONTROL_ATTRIBUTES: &[&str] = &[
    "name",
    "type",
    "value",
    "checked",
    "selected",
    "multiple",
    "label",
    "for",
    "disabled",
    "readonly",
    "digits-only",
    "placeholder",
    "maxlength",
    "min",
    "max",
    "step",
    "indeterminate",
    "expanded",
    "orientation",
    "inputmode",
    SELECTION_MODE_ATTRIBUTE,
];

/// Attributes the popup manager reads: what a popup opens against and where,
/// what it owns while it is up and what closes it, how long a tooltip waits
/// before it shows, what a context menu is the menu of, what a secondary press
/// on an element raises, whether a popup may open on its other side, the
/// element its arrow is, and whether the popup is up at all.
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
    "context-menu",
    "popup-flip",
    "popup-arrow",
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

/// Attributes the focus model reads: whether an element takes focus at all,
/// which keys it handles, its tab order, a scope's initial focus, and which
/// subtrees are scopes. A modal scope keeps focus inside itself until it
/// goes away. The four directions replace geometric arrow navigation.
const FOCUS_ATTRIBUTES: &[&str] = &[
    "focusable",
    "key-claims",
    "tab-index",
    "tabindex",
    "default-focus",
    "autofocus",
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
    "colspan",
    "rowspan",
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
    if COMPONENT_ELEMENTS.contains(&name) || SLOT_ELEMENTS.contains(&name) || TEMPLATE_ELEMENTS.contains(&name) {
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
        (&["ui-draw", "canvas"][..], IMAGE_SCENARIO),
        (CONTROL_ELEMENTS, CONTROL_SCENARIO),
        (INPUT_PROMPT_ELEMENTS, INPUT_PROMPT_SCENARIO),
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
                "table",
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
        fragment = entries(fragment, UiAuthoringEntryKind::Element, names, scenario);
    }
    let attributes = [
        (STRUCTURE_ATTRIBUTES, STRUCTURE_SCENARIO),
        (DOCUMENT_ATTRIBUTES, STRUCTURE_SCENARIO),
        (IMAGE_ATTRIBUTES, IMAGE_SCENARIO),
        (&["d", "stroke-width"][..], IMAGE_SCENARIO),
        (CONTROL_ATTRIBUTES, CONTROL_SCENARIO),
        (INPUT_PROMPT_ATTRIBUTES, INPUT_PROMPT_SCENARIO),
        (ACTION_ATTRIBUTES, ACTION_SCENARIO),
        (EVENT_ATTRIBUTES, ACTION_SCENARIO),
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
    for (_, attribute) in binding_attributes() {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::Attribute, attribute, BINDING_SCENARIO)
            .expect("binding attribute names are descriptor keys");
    }
    for slot in AUDIO_CUE_SLOTS {
        fragment = fragment
            .core_entry(UiAuthoringEntryKind::Attribute, slot.css_name, AUDIO_CUE_SCENARIO)
            .expect("audio cue attribute names are descriptor keys");
        if let Some(shorthand) = slot.shorthand {
            fragment = fragment
                .core_entry(UiAuthoringEntryKind::Attribute, shorthand, AUDIO_CUE_SCENARIO)
                .expect("audio cue shorthand attribute names are descriptor keys");
        }
    }
    fragment = fragment
        .core_entry(
            UiAuthoringEntryKind::Attribute,
            AUDIO_CUE_VOLUME_PROPERTY,
            AUDIO_CUE_SCENARIO,
        )
        .expect("audio cue volume attribute name is a descriptor key");
    fragment
}

/// Whether `name` is author data: a `data-` attribute outside the families the
/// engine names its own attributes in.
///
/// The engine reads nothing from author data, so no fragment declares it and
/// the compiler keeps it for the stylesheet rather than refusing it.
pub fn is_author_data_attribute(name: &str) -> bool {
    name.strip_prefix("data-").is_some_and(|rest| !rest.is_empty())
        && !ENGINE_DATA_FAMILIES.iter().any(|family| name.starts_with(family))
}

/// The event `name` spells in `data-on` and `data-on-stop`.
///
/// An event's name is its identifier in kebab case: `click`, `drag-over`. Only
/// an event the event table publishes has one, so a document cannot ask to
/// hear an event that never arrives.
pub fn authored_event(name: &str) -> Option<UiEventId> {
    UiEventId::ALL
        .iter()
        .zip(<UiEventId as AbiEnum>::ABI_VARIANTS)
        .find(|(_, variant)| spells_in_kebab_case(variant.name, name))
        .map(|(event, _)| *event)
        .filter(|event| UI_EVENT_TABLE.iter().any(|row| row.id == *event))
}

/// Whether `name` is `identifier` written in kebab case.
fn spells_in_kebab_case(identifier: &str, name: &str) -> bool {
    let mut kebab = String::with_capacity(identifier.len() + 2);
    for (index, character) in identifier.chars().enumerate() {
        if character.is_ascii_uppercase() && index > 0 {
            kebab.push('-');
        }
        kebab.push(character.to_ascii_lowercase());
    }
    kebab == name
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
