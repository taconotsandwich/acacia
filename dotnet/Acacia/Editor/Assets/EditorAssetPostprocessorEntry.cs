using Acacia.Engine;

namespace Acacia.Editor.Assets;

/// <summary>An asset postprocessor the generated declaration table lists.</summary>
internal sealed record EditorAssetPostprocessorEntry(
    Type PostprocessorType,
    int Order,
    Func<AssetPostprocessor> Create
);
