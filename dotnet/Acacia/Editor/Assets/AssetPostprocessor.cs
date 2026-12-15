using Acacia.Engine;

namespace Acacia.Editor.Assets;

/// <summary>
/// Runs after the editor imported assets. The editor finds each subclass in
/// the loaded editor code by its base class and creates it with its
/// parameterless constructor for each import. Postprocessors run in
/// <c>[ExecutionOrder]</c> order, lowest first; equal ones in assembly
/// reference order, then by type full name.
/// </summary>
public abstract class AssetPostprocessor
{
    /// <summary>
    /// After an import, once its assets are in the asset database and before
    /// <c>EditorEvents.AssetsChanged</c> is raised. A throw is reported and the
    /// other postprocessors still run.
    /// </summary>
    public virtual void OnPostprocessAllAssets(AssetChanges changes)
    {
    }
}
