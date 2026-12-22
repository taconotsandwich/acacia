namespace Acacia.Editor.Build;

public static class BuildPipeline
{
    public static BuildReport Build(BuildProfileId id, BuildOptions? options = null) =>
        EditorApi.Invoke<BuildReport>(
            EditorRoutes.BUILD_BUILD_PIPELINE_BUILD,
            EditorApi.Arg("id", id),
            EditorApi.Arg("options", options)
        );

    public static BuildReport Build(BuildProfile profile, BuildOptions? options = null) =>
        EditorApi.Invoke<BuildReport>(
            EditorRoutes.BUILD_BUILD_PIPELINE_BUILD,
            EditorApi.Arg("profile", profile),
            EditorApi.Arg("options", options)
        );

    public static void Clean(BuildProfileId id) =>
        EditorApi.Invoke(EditorRoutes.BUILD_BUILD_PIPELINE_CLEAN, EditorApi.Arg("id", id));
}
