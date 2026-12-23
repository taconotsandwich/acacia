using Acacia.Engine;
using Acacia.Engine.Tilemap2D;

namespace Acacia.Editor.Assets;

public static partial class EditorAssets
{
    /// <summary>
    /// Save <paramref name="data"/> as the <see cref="TileData2DAsset"/> at
    /// <paramref name="projectPath"/>, as one undo step.
    /// </summary>
    /// <returns>The id of the asset written.</returns>
    public static AssetId WriteTileData2D(string projectPath, TileData2D data, string undoLabel)
    {
        EditorApi.RequireBridge();
        ArgumentNullException.ThrowIfNull(data);
        return WriteBytes(projectPath, data.ToBytes(), undoLabel);
    }
}
