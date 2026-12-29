namespace Acacia.Editor.Assets;

/// <summary>
/// Turns one source file into imported asset data. An importer is a pure
/// function of its source: it runs in the import worker, away from the editor,
/// so editor-only APIs such as selection, windows and undo throw there.
/// </summary>
public abstract class AssetImporter
{
    /// <summary>
    /// Declares additional source inputs and asset dependencies before <see cref="Import"/> runs.
    /// </summary>
    public virtual void Analyze(AssetImportAnalysisContext context) { }

    public abstract void Import(AssetImportContext context);
}
