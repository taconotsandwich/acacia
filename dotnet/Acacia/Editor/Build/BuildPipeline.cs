namespace Acacia.Editor.Build;

public static class BuildPipeline
{
    public static IReadOnlyList<BuildProfile> GetProfiles() =>
        EditorApi.Invoke<IReadOnlyList<BuildProfile>>(EditorRoutes.BUILD_BUILD_PIPELINE_GET_PROFILES);

    public static BuildProfile GetActiveProfile() =>
        EditorApi.Invoke<BuildProfile>(EditorRoutes.BUILD_BUILD_PIPELINE_GET_ACTIVE_PROFILE);

    public static void SetActiveProfile(BuildProfileId id) =>
        EditorApi.Invoke(EditorRoutes.BUILD_BUILD_PIPELINE_SET_ACTIVE_PROFILE, EditorApi.Arg("id", id));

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

    public static BuildReport BuildAndRun(BuildProfileId id) =>
        EditorApi.Invoke<BuildReport>(EditorRoutes.BUILD_BUILD_PIPELINE_BUILD_AND_RUN, EditorApi.Arg("id", id));

    public static void Clean(BuildProfileId id) =>
        EditorApi.Invoke(EditorRoutes.BUILD_BUILD_PIPELINE_CLEAN, EditorApi.Arg("id", id));
}
