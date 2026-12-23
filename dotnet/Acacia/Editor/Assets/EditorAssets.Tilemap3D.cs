using Acacia.Engine;
using Acacia.Engine.Tilemap3D;

namespace Acacia.Editor.Assets;

public static partial class EditorAssets
{
    /// <summary>
    /// Save <paramref name="data"/> as the <see cref="TileData3DAsset"/> at
    /// <paramref name="projectPath"/>, as one undo step.
    /// </summary>
    /// <returns>The id of the asset written.</returns>
    public static AssetId WriteTileData3D(string projectPath, TileData3D data, string undoLabel)
    {
        EditorApi.RequireBridge();
        ArgumentNullException.ThrowIfNull(data);
        return WriteBytes(projectPath, data.ToBytes(), undoLabel);
    }
}
