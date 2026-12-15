namespace Acacia.Editor.Packages;

public sealed record EnginePackageSelection(
    IReadOnlyList<string> Requested,
    IReadOnlyList<string> Enabled);
