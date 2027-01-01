using Acacia.Editor.Authoring;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>The asset of an <see cref="AssetPreviewCall"/> as the host writes it.</summary>
internal sealed record AssetPreviewCallAsset(string Id, string Path, string Kind, string? DataType, string Revision)
{
    internal AssetPreviewAsset ToAsset() => new(AssetId.Parse(Id), Path, Kind, DataType, new EditorRevision(Revision));
}
