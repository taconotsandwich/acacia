using Acacia.Engine;

namespace Acacia.Editor.Authoring;

public sealed record AssetActionContext(
    string ActionId,
    AssetId Asset,
    string Path,
    IReadOnlyDictionary<string, string> Arguments
);
