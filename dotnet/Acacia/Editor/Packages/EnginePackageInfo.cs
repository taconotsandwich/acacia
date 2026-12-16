namespace Acacia.Editor.Packages;

public sealed record EnginePackageInfo(
    string Id,
    string DisplayName,
    string Description,
    bool Required,
    IReadOnlyList<string> Requires,
    bool Requested,
    bool Enabled
);
