namespace Acacia.Editor.Packages;

public static class EnginePackages
{
    public static EnginePackageState GetPackages() =>
        EditorApi.Invoke<EnginePackageState>(RouteIds.PROJECT_ENGINE_PACKAGES_LIST);

    /// <summary>
    /// Replace the whole list of packages the project requests. The result also lists what the request
    /// enables: the requested packages, the ones they require and the ones every project has.
    /// </summary>
    public static EnginePackageSelection SetRequested(IReadOnlyList<string> requested) =>
        EditorApi.Invoke<EnginePackageSelection>(
            RouteIds.PROJECT_ENGINE_PACKAGES_SET_ENABLED,
            EditorApi.Arg("enabled", requested)
        );
}
