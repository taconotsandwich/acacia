namespace Acacia.Editor.Packages;

public sealed record EnginePackageState(
    IReadOnlyList<string> Requested,
    IReadOnlyList<string> Enabled,
    IReadOnlyList<EnginePackageInfo> Packages
);
