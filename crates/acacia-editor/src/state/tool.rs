//! The editor's tool set: the built-in transform tools and the tools editor
//! plugins declare, each known by its id.

use acacia_script_manifest::editor::EDITOR_BUILTIN_TOOL_IDS;

impl super::EditorPanelSnapshot {
    pub fn tool_dimension(&self, view: i32) -> &'static str {
        self.nodes
            .iter()
            .find(|node| node.id == self.selected_node_id)
            .map(|node| acacia_node::engine::node_dimension_as_serialized_key(node.dimension))
            .unwrap_or(if view == 1 { "2d" } else { "3d" })
    }
}

/// A tool the editor always has. Its id is also its built-in icon id.
#[repr(usize)]
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum BuiltinTool {
    Select = 0,
    Move = 1,
    Rotate = 2,
    Scale = 3,
    Universal = 4,
    Rect = 5,
}

const _: () = assert!(BuiltinTool::ALL.len() == EDITOR_BUILTIN_TOOL_IDS.len());

impl BuiltinTool {
    pub const ALL: [Self; 6] = [
        Self::Select,
        Self::Move,
        Self::Rotate,
        Self::Scale,
        Self::Universal,
        Self::Rect,
    ];

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.id() == id)
    }

    pub const fn id(self) -> &'static str {
        EDITOR_BUILTIN_TOOL_IDS[self as usize]
    }

    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Move => "Move",
            Self::Rotate => "Rotate",
            Self::Scale => "Scale",
            Self::Universal => "Universal",
            Self::Rect => "Rect",
        }
    }

    const fn order(self) -> i32 {
        match self {
            Self::Select => 0,
            Self::Move => 10,
            Self::Rotate => 20,
            Self::Scale => 30,
            Self::Universal => 40,
            Self::Rect => 50,
        }
    }
}

/// A tool's id: a built-in id such as `"move"`, or the id a plugin declares.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ToolId(String);

impl ToolId {
    pub fn new(id: impl Into<String>) -> Self {
        Self(id.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The built-in tool this id names, if any.
    pub fn builtin(&self) -> Option<BuiltinTool> {
        BuiltinTool::from_id(&self.0)
    }
}

impl From<BuiltinTool> for ToolId {
    fn from(tool: BuiltinTool) -> Self {
        Self::new(tool.id())
    }
}

/// What a tool's button shows.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToolIcon {
    /// One of the editor's own icons, by id.
    Builtin(String),
    /// An image in the project, by asset path, as a script icon is given.
    Asset(String),
    /// An image a package editor linked into the editor embeds, by its
    /// `package://<package>/<path>` path.
    Embedded { path: String, bytes: &'static [u8] },
    /// The default tool icon, for a declared icon the project does not have.
    Default,
}

/// One tool in the tool set.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolEntry {
    pub id: ToolId,
    pub display_name: String,
    pub icon: ToolIcon,
    pub order: i32,
    pub dimensions: Vec<String>,
    /// The descriptor key of the component or script a selected node must
    /// hold while the tool is active, such as `acacia.render3d.Camera3D`.
    pub component_target: Option<String>,
}

impl ToolEntry {
    /// A validated declaration, with a project asset path or engine builtin icon.
    pub fn declared(
        id: impl Into<String>,
        display_name: impl Into<String>,
        icon: impl Into<String>,
        order: i32,
    ) -> Self {
        let icon = icon.into();
        let icon = match icon.strip_prefix("builtin:") {
            Some(name) => ToolIcon::Builtin(name.to_owned()),
            None => ToolIcon::Asset(icon),
        };
        Self {
            id: ToolId::new(id),
            display_name: display_name.into(),
            icon,
            order,
            dimensions: Vec::new(),
            component_target: None,
        }
    }

    /// The tool, active only while a selected node holds `target`.
    pub fn with_component_target(mut self, target: Option<String>) -> Self {
        self.component_target = target;
        self
    }

    pub fn with_dimensions(mut self, dimensions: Vec<String>) -> Self {
        self.dimensions = dimensions;
        self
    }

    pub fn supports_dimension(&self, dimension: &str) -> bool {
        self.dimensions.is_empty() || self.dimensions.iter().any(|entry| entry == dimension)
    }

    fn builtin(tool: BuiltinTool) -> Self {
        Self {
            id: tool.into(),
            display_name: tool.display_name().to_string(),
            icon: ToolIcon::Builtin(tool.id().to_owned()),
            order: tool.order(),
            dimensions: Vec::new(),
            component_target: None,
        }
    }
}

/// The tools the editor can activate, sorted by order and then id.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ToolSet {
    entries: Vec<ToolEntry>,
}

impl Default for ToolSet {
    fn default() -> Self {
        Self {
            entries: BuiltinTool::ALL.into_iter().map(ToolEntry::builtin).collect(),
        }
    }
}

impl ToolSet {
    pub(super) fn for_selection(&self, holds: impl Fn(&str) -> bool) -> Self {
        let mut tools = self.clone();
        tools
            .entries
            .retain(|tool| tool.component_target.as_deref().is_none_or(&holds));
        tools
    }

    pub fn entries(&self) -> &[ToolEntry] {
        &self.entries
    }

    pub fn get(&self, id: &str) -> Option<&ToolEntry> {
        self.entries.iter().find(|entry| entry.id.as_str() == id)
    }

    /// `id` when the set has it, otherwise Select.
    pub(super) fn known(&self, id: &ToolId) -> ToolId {
        match self.get(id.as_str()) {
            Some(entry) => entry.id.clone(),
            None => BuiltinTool::Select.into(),
        }
    }

    /// Replace the declared tools, returning the ones refused because their
    /// id is a built-in id or one an earlier declared tool took.
    pub(super) fn replace_declared(&mut self, declared: Vec<ToolEntry>) -> Vec<ToolEntry> {
        let mut set = Self::default();
        let mut refused = Vec::new();
        for entry in declared {
            if set.get(entry.id.as_str()).is_some() {
                refused.push(entry);
            } else {
                set.entries.push(entry);
            }
        }
        set.entries
            .sort_by(|left, right| (left.order, &left.id).cmp(&(right.order, &right.id)));
        *self = set;
        refused
    }
}
