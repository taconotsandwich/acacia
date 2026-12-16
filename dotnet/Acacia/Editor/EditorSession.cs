namespace Acacia.Editor;

/// <summary>Information about the currently opened editor project.</summary>
public sealed record EditorSession(
    string ProjectPath,
    string ProjectName,
    Version EngineVersion,
    bool IsDirty,
    PlayModeState PlayModeState
);
