using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

public sealed record AssetImporterDescriptor(
    string Id,
    string AlgorithmVersion,
    string Package,
    IReadOnlyList<string> Extensions,
    AssetImportStage Stage
);
