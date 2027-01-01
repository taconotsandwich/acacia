namespace Acacia.Editor.Assets;

/// <summary>
/// Runs in the editor only after the editor imported assets; postprocessors do
/// not run during standalone <c>acacia import</c> or player builds
/// (<c>acacia build</c>). The editor finds each subclass in the loaded editor
/// code by its base class and creates it with its parameterless constructor for
/// each import. Postprocessors run in <c>[ExecutionOrder]</c> order, lowest
/// first; equal ones in assembly reference order, then by type full name.
/// </summary>
public abstract class AssetPostprocessor
{
    /// <summary>
    /// After an editor import, once its assets are in the asset database and
    /// before <c>EditorEvents.AssetsChanged</c> is raised. A throw is reported
    /// and the other postprocessors still run.
    /// </summary>
    protected virtual void OnPostprocessAllAssets(AssetChanges changes) { }

    internal void CallPostprocessAllAssets(AssetChanges changes) => OnPostprocessAllAssets(changes);
}
