namespace Acacia.Editor.Build;

public static class BuildPipeline
{
    public static BuildReport Build(BuildProfileId id, BuildOptions? options = null) =>
        EditorApi.Invoke<BuildReport>(
            RouteIds.PROJECT_BUILD,
            EditorApi.Arg("id", id),
            EditorApi.Arg("options", options)
        );

    public static BuildReport Build(BuildProfile profile, BuildOptions? options = null) =>
        EditorApi.Invoke<BuildReport>(
            RouteIds.PROJECT_BUILD,
            EditorApi.Arg("profile", profile),
            EditorApi.Arg("options", options)
        );

    public static void Clean(BuildProfileId id) => EditorApi.Invoke(RouteIds.PROJECT_CLEAN, EditorApi.Arg("id", id));
}
