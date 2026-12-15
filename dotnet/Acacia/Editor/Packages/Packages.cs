namespace Acacia.Editor.Packages;

public sealed record EnginePackageInfo(
    string Id,
    string DisplayName,
    string Description,
    bool Required,
    IReadOnlyList<string> Requires,
    bool Requested,
    bool Enabled);

public sealed record EnginePackageState(
    IReadOnlyList<string> Requested,
    IReadOnlyList<string> Enabled,
    IReadOnlyList<EnginePackageInfo> Packages);

public sealed record EnginePackageSelection(
    IReadOnlyList<string> Requested,
    IReadOnlyList<string> Enabled);

public static class EnginePackages
{
    public static EnginePackageState GetPackages() =>
        EditorApi.Invoke<EnginePackageState>(EditorRoutes.PACKAGES_ENGINE_PACKAGES_GET_PACKAGES);

    public static EnginePackageSelection SetEnabled(IReadOnlyList<string> enabled) =>
        EditorApi.Invoke<EnginePackageSelection>(
            EditorRoutes.PACKAGES_ENGINE_PACKAGES_SET_ENABLED,
            EditorApi.Arg("enabled", enabled));
}
