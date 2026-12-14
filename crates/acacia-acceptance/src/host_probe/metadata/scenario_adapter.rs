#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub enum ScenarioAdapter {
    RuntimePlay,
    NavigationQuery,
    InputFrame,
    SemanticUi,
    AssetServer,
    EditorSession,
    EditorNdjsonProcess,
    CargoProcess,
    CliProcess,
    Loopback,
    ManagedCoreclr,
    ManagedNativeaot,
    GpuReadback,
}

impl ScenarioAdapter {
    pub(crate) fn parse(value: &str) -> Option<Self> {
        match value {
            "runtime-play" => Some(Self::RuntimePlay),
            "navigation-query" => Some(Self::NavigationQuery),
            "input-frame" => Some(Self::InputFrame),
            "semantic-ui" => Some(Self::SemanticUi),
            "asset-server" => Some(Self::AssetServer),
            "editor-session" => Some(Self::EditorSession),
            "editor-ndjson-process" => Some(Self::EditorNdjsonProcess),
            "cargo-process" => Some(Self::CargoProcess),
            "cli-process" => Some(Self::CliProcess),
            "loopback" => Some(Self::Loopback),
            "managed-coreclr" => Some(Self::ManagedCoreclr),
            "managed-nativeaot" => Some(Self::ManagedNativeaot),
            "gpu-readback" => Some(Self::GpuReadback),
            _ => None,
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::RuntimePlay => "runtime-play",
            Self::NavigationQuery => "navigation-query",
            Self::InputFrame => "input-frame",
            Self::SemanticUi => "semantic-ui",
            Self::AssetServer => "asset-server",
            Self::EditorSession => "editor-session",
            Self::EditorNdjsonProcess => "editor-ndjson-process",
            Self::CargoProcess => "cargo-process",
            Self::CliProcess => "cli-process",
            Self::Loopback => "loopback",
            Self::ManagedCoreclr => "managed-coreclr",
            Self::ManagedNativeaot => "managed-nativeaot",
            Self::GpuReadback => "gpu-readback",
        }
    }
}
