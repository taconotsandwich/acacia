use core::fmt;

use serde::{Deserialize, Serialize};

/// Canonical editor event kinds shared by editor host, plugins, and the managed editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum EditorEventKind {
    PlayModeChanged,
    SelectionChanged,
    HierarchyChanged,
    WorldChanged,
    UndoChanged,
    #[serde(rename = "terrain2dPointSelectionChanged")]
    Terrain2DPointSelectionChanged,
    #[serde(rename = "tilemap3dBrushChanged")]
    Tilemap3DBrushChanged,
    BuildStarted,
    BuildFinished,
    AssetsChanged,
    ConsoleEntryReceived,
    ProfilerFrameReceived,
}

impl EditorEventKind {
    /// Every canonical editor event kind.
    pub const ALL: [Self; 12] = [
        Self::PlayModeChanged,
        Self::SelectionChanged,
        Self::HierarchyChanged,
        Self::WorldChanged,
        Self::UndoChanged,
        Self::Terrain2DPointSelectionChanged,
        Self::Tilemap3DBrushChanged,
        Self::BuildStarted,
        Self::BuildFinished,
        Self::AssetsChanged,
        Self::ConsoleEntryReceived,
        Self::ProfilerFrameReceived,
    ];

    /// Wire name of this editor event kind.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::PlayModeChanged => "playModeChanged",
            Self::SelectionChanged => "selectionChanged",
            Self::HierarchyChanged => "hierarchyChanged",
            Self::WorldChanged => "worldChanged",
            Self::UndoChanged => "undoChanged",
            Self::Terrain2DPointSelectionChanged => "terrain2dPointSelectionChanged",
            Self::Tilemap3DBrushChanged => "tilemap3dBrushChanged",
            Self::BuildStarted => "buildStarted",
            Self::BuildFinished => "buildFinished",
            Self::AssetsChanged => "assetsChanged",
            Self::ConsoleEntryReceived => "consoleEntryReceived",
            Self::ProfilerFrameReceived => "profilerFrameReceived",
        }
    }

    /// Parses a wire name into its [`EditorEventKind`].
    pub fn from_wire(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == value)
    }
}

impl fmt::Display for EditorEventKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::EditorEventKind;

    #[test]
    fn wire_names_round_trip() {
        for kind in EditorEventKind::ALL {
            assert_eq!(EditorEventKind::from_wire(kind.as_str()), Some(kind));
            let json = serde_json::to_string(&kind).expect("serialize");
            assert_eq!(json, format!("\"{}\"", kind.as_str()));
            let parsed: EditorEventKind = serde_json::from_str(&json).expect("deserialize");
            assert_eq!(parsed, kind);
        }
        assert_eq!(EditorEventKind::from_wire("unknownEvent"), None);
    }
}
