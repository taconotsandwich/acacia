namespace Acacia.Editor.Packages;

public static class EnginePackages
{
    public static EnginePackageState GetPackages() =>
        EditorApi.Invoke<EnginePackageState>(EditorRoutes.PACKAGES_ENGINE_PACKAGES_GET_PACKAGES);

    public static EnginePackageSelection SetEnabled(IReadOnlyList<string> enabled) =>
        EditorApi.Invoke<EnginePackageSelection>(
            EditorRoutes.PACKAGES_ENGINE_PACKAGES_SET_ENABLED,
            EditorApi.Arg("enabled", enabled)
        );
}
