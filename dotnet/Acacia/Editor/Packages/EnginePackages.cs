namespace Acacia.Editor.Packages;

public static class EnginePackages
{
    public static EnginePackageState GetPackages() =>
        EditorApi.Invoke<EnginePackageState>(RouteIds.PROJECT_ENGINE_PACKAGES_LIST);

    public static EnginePackageSelection SetEnabled(IReadOnlyList<string> enabled) =>
        EditorApi.Invoke<EnginePackageSelection>(
            RouteIds.PROJECT_ENGINE_PACKAGES_SET_ENABLED,
            EditorApi.Arg("enabled", enabled)
        );
}
