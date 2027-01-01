//! What each window tells the platform's assistive technology, and what it is
//! asked in return.
//!
//! This is the platform exchange, not a document model. The engine states what
//! one window means now; this keeps what it last said and hands the backend the
//! difference, so a backend pushes a change rather than a whole tree every
//! frame. Nothing here knows what a document is: a node is an opaque id, a role
//! the platform understands, and the facts a screen reader announces.
//!
//! Identity is the producer's. A node id means whatever the engine says it
//! means and is only ever compared, so the same element keeps the same id
//! across frames and a platform client's focus survives a change beside it.
//!
//! Coordinates are physical window pixels, like every other platform fact here.
//! Converting from whatever space a producer works in is the producer's job: it
//! knows its own placement and the window's scale.

use std::collections::BTreeMap;

use acacia_ecs::Resource;

use acacia_core::WindowId;

/// One node's identity inside a window's accessibility tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowAccessibilityNodeId(pub u64);

/// What a platform client announces a node as.
///
/// These are the roles every supported platform has a native equivalent for. A
/// producer with a richer vocabulary maps onto the closest one rather than
/// inventing a role no backend can express.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAccessibilityRole {
    /// The root of one window's tree.
    Window,
    /// A container that means nothing on its own.
    Group,
    /// A dialog box, such as an HTML `<dialog>`.
    Dialog,
    /// Text a reader announces.
    Label,
    /// A picture.
    Image,
    /// Something that is invoked.
    Button,
    /// Something that is on or off.
    CheckBox,
    /// One choice among the several its group offers.
    Radio,
    /// A number within a range.
    Slider,
    /// Editable text.
    TextInput,
    /// Multi-line editable text.
    MultilineTextInput,
    /// One run of text carrying character layout inside a text container.
    TextRun,
    /// A report of how far along work is.
    Progress,
    ComboBox,
    ListBox,
    Option,
    Tree,
    TreeItem,
    Table,
    Row,
    Cell,
    ColumnHeader,
    RowHeader,
    Tab,
    TabList,
    TabPanel,
    Disclosure,
    Splitter,
    Heading,
    Link,
    Navigation,
    Main,
    Banner,
    ContentInfo,
    Complementary,
    Region,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowAccessibilityOrientation {
    Horizontal,
    Vertical,
}

/// Reading direction of a text run.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum WindowAccessibilityTextDirection {
    #[default]
    LeftToRight,
    RightToLeft,
}

/// Character layout of one text run node.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowAccessibilityTextRun {
    /// Reading direction of the run.
    pub direction: WindowAccessibilityTextDirection,
    /// UTF-8 byte length of each character in the run's text value.
    pub character_lengths: Vec<u8>,
    /// Position of each character from the run's leading edge, in physical pixels.
    pub character_positions: Vec<f32>,
    /// Advance width of each character, in physical pixels.
    pub character_widths: Vec<f32>,
}

/// One end of a text selection inside a text run node.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowAccessibilityTextPosition {
    /// The text run node containing this position.
    pub node: WindowAccessibilityNodeId,
    /// Character index inside the run's `character_lengths`, or its length for the end of the run.
    pub character_index: usize,
}

/// Text selection or caret position inside a text container.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WindowAccessibilityTextSelection {
    /// The stationary end of the selection, equal to `focus` for a caret.
    pub anchor: WindowAccessibilityTextPosition,
    /// The active end of the selection, where the caret sits.
    pub focus: WindowAccessibilityTextPosition,
}

/// The value a node holds.
#[derive(Debug, Clone, Default, PartialEq)]
pub enum WindowAccessibilityValue {
    /// The node holds no value.
    #[default]
    None,
    Text(String),
    Toggle(bool),
    Number {
        value: f64,
        min: f64,
        max: f64,
    },
}

/// What the platform may ask of a node.
///
/// A producer advertises only what it will actually carry out, so a client
/// never offers a user an action that does nothing.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowAccessibilityActions {
    pub focus: bool,
    pub invoke: bool,
    pub set_value: bool,
    pub set_text: bool,
    pub set_text_selection: bool,
    pub replace_selected_text: bool,
}

impl WindowAccessibilityActions {
    /// Whether this node offers nothing.
    pub fn is_empty(self) -> bool {
        self == Self::default()
    }
}

/// One node of a window's accessibility tree.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct WindowAccessibilityTableInfo {
    pub row_index: Option<u32>,
    pub column_index: Option<u32>,
    pub row_count: Option<u32>,
    pub column_count: Option<u32>,
    /// The rows a cell spans, from its `rowspan`.
    pub row_span: Option<u32>,
    /// The columns a cell spans, from its `colspan`.
    pub column_span: Option<u32>,
    pub sort_ascending: Option<bool>,
}

/// One node of a window's accessibility tree.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowAccessibilityNode {
    pub table: Option<WindowAccessibilityTableInfo>,
    pub level: Option<u32>,
    pub id: WindowAccessibilityNodeId,
    pub role: WindowAccessibilityRole,
    pub name: Option<String>,
    pub description: Option<String>,
    pub value: WindowAccessibilityValue,
    /// `[x, y, width, height]` in physical window pixels.
    pub bounds: [f32; 4],
    /// Children in the order a reader walks them.
    pub children: Vec<WindowAccessibilityNodeId>,
    pub active_descendant: Option<WindowAccessibilityNodeId>,
    /// The dialog blocks interaction with its document.
    pub modal: bool,
    pub disabled: bool,
    pub read_only: bool,
    pub selected: bool,
    pub expanded: Option<bool>,
    pub orientation: Option<WindowAccessibilityOrientation>,
    pub text_run: Option<WindowAccessibilityTextRun>,
    pub text_selection: Option<WindowAccessibilityTextSelection>,
    pub actions: WindowAccessibilityActions,
}

/// What one window means right now.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowAccessibilityTree {
    pub root: Option<WindowAccessibilityNodeId>,
    pub focus: Option<WindowAccessibilityNodeId>,
    /// Every node, parents before their children.
    pub nodes: Vec<WindowAccessibilityNode>,
}

/// What changed about one window since the backend last read it.
///
/// `changed` carries whole nodes because a platform adapter replaces a node
/// rather than patching fields; `removed` names what is gone, so an adapter can
/// drop it without diffing the tree itself.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct WindowAccessibilityUpdate {
    pub root: Option<WindowAccessibilityNodeId>,
    pub focus: Option<WindowAccessibilityNodeId>,
    pub changed: Vec<WindowAccessibilityNode>,
    pub removed: Vec<WindowAccessibilityNodeId>,
}

impl WindowAccessibilityUpdate {
    /// Whether the platform would learn nothing from this.
    pub fn is_empty(&self) -> bool {
        self.changed.is_empty() && self.removed.is_empty()
    }
}

/// What the platform asked of a node.
#[derive(Debug, Clone, PartialEq)]
pub enum WindowAccessibilityRequest {
    /// Move keyboard focus to the node.
    Focus,
    /// Perform the node's default action, the way a click performs it.
    Invoke,
    /// Set the node's number.
    SetValue(f64),
    /// Replace the node's text.
    SetText(String),
    /// Set the node's text selection.
    SetTextSelection(WindowAccessibilityTextSelection),
    /// Replace the node's currently selected text.
    ReplaceSelectedText(String),
}

/// One thing the platform asked, and of what.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowAccessibilityAction {
    pub window: WindowId,
    pub target: WindowAccessibilityNodeId,
    pub request: WindowAccessibilityRequest,
}

/// What one window last published, kept so the next publish is a difference.
#[derive(Debug, Default)]
struct PublishedWindow {
    root: Option<WindowAccessibilityNodeId>,
    focus: Option<WindowAccessibilityNodeId>,
    nodes: BTreeMap<WindowAccessibilityNodeId, WindowAccessibilityNode>,
    changed: BTreeMap<WindowAccessibilityNodeId, WindowAccessibilityNode>,
    removed: std::collections::BTreeSet<WindowAccessibilityNodeId>,
    dirty: bool,
}

/// The per-window accessibility exchange.
///
/// The engine publishes; the backend takes updates and reports what the
/// platform asked. Both directions are drained by their reader, so nothing is
/// delivered twice and a frame nobody read still lands in the next one.
#[derive(Debug, Default)]
pub struct WindowAccessibility {
    windows: BTreeMap<WindowId, PublishedWindow>,
    actions: Vec<WindowAccessibilityAction>,
}

impl Resource for WindowAccessibility {}

impl WindowAccessibility {
    /// State what `window` means now, accumulating the difference from what was
    /// last published for it.
    ///
    /// Publishing the same tree twice adds nothing: a node the platform already
    /// holds is only sent again when a fact about it changed.
    pub fn publish(&mut self, window: WindowId, tree: WindowAccessibilityTree) {
        let published = self.windows.entry(window).or_default();
        let mut nodes = BTreeMap::new();
        for node in tree.nodes {
            published.removed.remove(&node.id);
            match published.nodes.get(&node.id) {
                Some(previous) if *previous == node => {}
                _ => {
                    published.changed.insert(node.id, node.clone());
                    published.dirty = true;
                }
            }
            nodes.insert(node.id, node);
        }
        for gone in published.nodes.keys() {
            if !nodes.contains_key(gone) {
                published.changed.remove(gone);
                published.removed.insert(*gone);
                published.dirty = true;
            }
        }
        if published.root != tree.root || published.focus != tree.focus {
            published.dirty = true;
        }
        published.nodes = nodes;
        published.root = tree.root;
        published.focus = tree.focus;
    }

    /// Whether a statement of `window` is held: one was published and the
    /// window was not forgotten since.
    ///
    /// A producer that states a window only when what it means changed asks
    /// this first: an exchange that holds nothing of the window has
    /// everything to learn.
    pub fn holds(&self, window: WindowId) -> bool {
        self.windows.contains_key(&window)
    }

    /// Say everything about `window` again.
    ///
    /// A platform client that has just started listening holds nothing, so the
    /// difference since the last frame would leave it with a tree full of holes.
    /// This makes the next read a whole tree instead.
    pub fn resend(&mut self, window: WindowId) {
        let Some(published) = self.windows.get_mut(&window) else {
            return;
        };
        published.changed.clone_from(&published.nodes);
        published.removed.clear();
        published.dirty = true;
    }

    /// The change `window` has not been told about yet, or `None` when it has
    /// nothing to learn. Taking it clears it.
    pub fn take_update(&mut self, window: WindowId) -> Option<WindowAccessibilityUpdate> {
        let published = self.windows.get_mut(&window)?;
        if !published.dirty {
            return None;
        }
        published.dirty = false;
        Some(WindowAccessibilityUpdate {
            root: published.root,
            focus: published.focus,
            changed: std::mem::take(&mut published.changed).into_values().collect(),
            removed: std::mem::take(&mut published.removed).into_iter().collect(),
        })
    }

    /// Report what the platform asked of one node.
    pub fn request(
        &mut self,
        window: WindowId,
        target: WindowAccessibilityNodeId,
        request: WindowAccessibilityRequest,
    ) {
        self.actions.push(WindowAccessibilityAction {
            window,
            target,
            request,
        });
    }

    /// Take everything the platform asked since the last time anyone looked, in
    /// the order it was asked.
    pub fn take_actions(&mut self) -> Vec<WindowAccessibilityAction> {
        std::mem::take(&mut self.actions)
    }

    /// Whether the platform is waiting on anything.
    pub fn has_actions(&self) -> bool {
        !self.actions.is_empty()
    }

    /// Forget a window that is gone, so its ids are not held against a window
    /// that reuses them.
    pub fn forget(&mut self, window: WindowId) {
        self.windows.remove(&window);
        self.actions.retain(|action| action.window != window);
    }
}

#[cfg(test)]
#[path = "tests/accessibility/mod.rs"]
mod tests;
