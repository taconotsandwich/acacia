namespace Acacia.Editor.Inspection;

/// <summary>Where an editor assembly comes from; a higher level's component editor or field drawer wins.</summary>
internal enum ComponentEditorLevel
{
    /// <summary>Acacia.Editor itself.</summary>
    Engine,

    /// <summary>An editor plugin assembly the editor is configured to load.</summary>
    Package,

    /// <summary>The open project's script assembly.</summary>
    Project,
}
