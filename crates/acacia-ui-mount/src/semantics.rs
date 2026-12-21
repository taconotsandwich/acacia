//! What a mounted document means to a reader that cannot see it.
//!
//! The semantic tree is derived, never authored a second time: every fact in it
//! comes from the shared document and the mounted state beside it, read through
//! [`MountedDom`](crate::mounted::MountedDom). There is no semantic document
//! model, no mirror of authored attributes, and nothing a consumer may write
//! into. A node's identity is the same opaque [`UIElementId`] every other
//! public surface addresses it by, so a platform client and a game script name
//! the same element.
//!
//! What is included is what the player can perceive: an element the style
//! resolved to `display: none` contributes nothing and neither does anything
//! under it, and an element resolved to `visibility: hidden` contributes
//! nothing itself while a descendant that resolves back to `visibility:
//! visible` reappears under the nearest included ancestor. That is the same
//! gate paint and hit testing apply, so semantics never announces something
//! that is not there.
//!
//! Only mounted authored elements exist today. Derived boxes, popup instances
//! and recycled item-template instances are not in the runtime yet; when they
//! arrive they are mounted nodes like any other and this walk derives them
//! without a second path.

mod derive;
mod table;
mod tree;

use acacia_core::Entity;
use acacia_ui_api::UIElementId;

/// The authored attribute that names an element's role.
pub const ROLE_ATTRIBUTE: &str = "role";

/// The authored attribute that names an element.
pub const LABEL_ATTRIBUTE: &str = "aria-label";

/// The authored attribute that describes an element beyond its name.
pub const DESCRIPTION_ATTRIBUTE: &str = "aria-description";

/// The authored attribute that states an element's value.
pub const VALUE_ATTRIBUTE: &str = "aria-valuetext";

/// What kind of thing an element is.
///
/// The engine derives a role from what the element actually is -- the control
/// the input path drives, the picture the painter draws, the text it carries --
/// and an author names one explicitly with `role`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UISemanticRole {
    /// The mounted document itself.
    Document,
    /// A box that arranges other elements and means nothing on its own.
    Group,
    /// A dialog box, such as `<dialog>`.
    Dialog,
    /// Text a reader announces.
    Label,
    /// A picture.
    Image,
    /// An element that is invoked.
    Button,
    /// A control that is on or off.
    CheckBox,
    /// One choice among the several its group offers, of which one is taken.
    Radio,
    /// A control holding a number within a range.
    Slider,
    /// A control holding editable text.
    TextInput,
    /// A report of how far along work is, which nothing but the work changes.
    Progress,
    /// A popup-backed selection control.
    ComboBox,
    /// A list of selectable options.
    ListBox,
    /// One selectable option.
    Option,
    Tab,
    TabList,
    TabPanel,
    Disclosure,
    Splitter,
    Tree,
    TreeItem,
    Table,
    Row,
    Cell,
    ColumnHeader,
    RowHeader,
    Heading,
    Link,
    Navigation,
    Main,
    Banner,
    ContentInfo,
    Complementary,
    Region,
}

impl UISemanticRole {
    /// Every role an author may name, in the order they are declared here.
    pub const ALL: &'static [Self] = &[
        Self::Document,
        Self::Group,
        Self::Dialog,
        Self::Label,
        Self::Image,
        Self::Button,
        Self::CheckBox,
        Self::Radio,
        Self::Slider,
        Self::TextInput,
        Self::Progress,
        Self::ComboBox,
        Self::ListBox,
        Self::Option,
        Self::Tab,
        Self::TabList,
        Self::TabPanel,
        Self::Disclosure,
        Self::Splitter,
        Self::Tree,
        Self::TreeItem,
        Self::Table,
        Self::Row,
        Self::Cell,
        Self::ColumnHeader,
        Self::RowHeader,
        Self::Heading,
        Self::Link,
        Self::Navigation,
        Self::Main,
        Self::Banner,
        Self::ContentInfo,
        Self::Complementary,
        Self::Region,
    ];

    /// The WAI-ARIA role name `role` uses for this role.
    pub fn authored_name(self) -> &'static str {
        match self {
            Self::Document => "document",
            Self::Group => "group",
            Self::Dialog => "dialog",
            Self::Label => "label",
            Self::Image => "img",
            Self::Button => "button",
            Self::CheckBox => "checkbox",
            Self::Radio => "radio",
            Self::Slider => "slider",
            Self::TextInput => "textbox",
            Self::Progress => "progressbar",
            Self::ComboBox => "combobox",
            Self::ListBox => "listbox",
            Self::Option => "option",
            Self::Tab => "tab",
            Self::TabList => "tablist",
            Self::TabPanel => "tabpanel",
            Self::Disclosure => "disclosure",
            Self::Splitter => "separator",
            Self::Tree => "tree",
            Self::TreeItem => "treeitem",
            Self::Table => "table",
            Self::Row => "row",
            Self::Cell => "cell",
            Self::ColumnHeader => "columnheader",
            Self::RowHeader => "rowheader",
            Self::Heading => "heading",
            Self::Link => "link",
            Self::Navigation => "navigation",
            Self::Main => "main",
            Self::Banner => "banner",
            Self::ContentInfo => "contentinfo",
            Self::Complementary => "complementary",
            Self::Region => "region",
        }
    }

    /// Whether this role derives its accessible name from its subtree contents
    /// when no explicit `aria-label` or associated `<label>` supplies one.
    pub fn supports_name_from_content(self) -> bool {
        matches!(
            self,
            Self::Label
                | Self::Button
                | Self::CheckBox
                | Self::Radio
                | Self::Option
                | Self::Tab
                | Self::Disclosure
                | Self::TreeItem
                | Self::Cell
                | Self::ColumnHeader
                | Self::RowHeader
                | Self::Heading
                | Self::Link
        )
    }

    /// The role `name` stands for, or `None` when it names none. An authored
    /// name the engine does not publish leaves the element with the role it
    /// derives from what it is, so a misspelling never erases a control's
    /// meaning.
    pub fn from_authored(name: &str) -> Option<Self> {
        let trimmed = name.trim();
        Self::ALL
            .iter()
            .copied()
            .find(|role| role.authored_name().eq_ignore_ascii_case(trimmed))
    }
}

/// What is true of an element right now.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UISemanticState {
    /// The control refuses input, itself or through the control containing it.
    pub disabled: bool,
    /// The text field allows selection but refuses edits.
    pub read_only: bool,
    pub orientation: Option<acacia_window::WindowAccessibilityOrientation>,
    /// The element holds its canvas's keyboard focus.
    pub focused: bool,
    /// The two-state control is on.
    pub checked: bool,
    /// The control can say neither one thing nor the other: a box standing for
    /// several others that disagree, or work that cannot say how far along it
    /// is.
    pub indeterminate: bool,
    /// This element is part of its control's selection.
    pub selected: bool,
    /// Whether a disclosure or popup control is expanded.
    pub expanded: Option<bool>,
}

/// What a platform client may ask of an element.
///
/// Only what the runtime can actually carry out is advertised: an action here
/// is one the ordinary focus and control paths already perform for a pointer or
/// a key, never an accessibility-only entry point.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UISemanticActions {
    /// Keyboard focus may be moved to it.
    pub focus: bool,
    /// It can be invoked, the way a click invokes it.
    pub invoke: bool,
    /// Its number may be set within its range.
    pub set_value: bool,
    /// Its text may be replaced.
    pub set_text: bool,
}

impl UISemanticActions {
    /// Whether this element offers nothing.
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// The value an element holds.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum UISemanticValue {
    /// The element holds no value.
    #[default]
    None,
    /// A string: an authored `aria-valuetext`, or a text input's text.
    Text(String),
    /// A two-state control's state.
    Toggle(bool),
    /// A number and the range it moves in.
    Number { value: f32, min: f32, max: f32 },
}

/// One element, as a platform client reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct UISemanticNode {
    /// One-based logical level of a row in a virtualized tree.
    pub level: Option<u32>,
    pub table: Option<acacia_window::WindowAccessibilityTableInfo>,
    /// The identity every public surface addresses this element by.
    pub id: UIElementId,
    /// The mounted entity this was derived from, for an in-process consumer.
    pub node: Entity,
    pub role: UISemanticRole,
    /// What the element is called, or `None` when it is unnamed.
    pub name: Option<String>,
    /// What the element is beyond its name.
    pub description: Option<String>,
    pub value: UISemanticValue,
    pub state: UISemanticState,
    /// The element's box in canvas coordinates: `[x, y, width, height]`.
    pub bounds: [f32; 4],
    /// The nearest included ancestor, or `None` for the root.
    pub parent: Option<UIElementId>,
    /// Included children, in document order.
    pub children: Vec<UIElementId>,
    /// Provisional active option while keyboard focus remains on its owner.
    pub active_descendant: Option<UIElementId>,
    pub actions: UISemanticActions,
}

/// What one mounted document means, in document order with the root first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct UISemanticTree {
    /// The document element, or `None` when nothing is perceivable.
    pub root: Option<UIElementId>,
    /// The element holding keyboard focus, when it is in the tree.
    pub focus: Option<UIElementId>,
    /// Every included element, parents before their children.
    pub nodes: Vec<UISemanticNode>,
}

impl UISemanticTree {
    /// The node `id` names, or `None`.
    pub fn get(&self, id: UIElementId) -> Option<&UISemanticNode> {
        self.nodes.iter().find(|node| node.id == id)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = &UISemanticNode> {
        self.nodes.iter()
    }
}
