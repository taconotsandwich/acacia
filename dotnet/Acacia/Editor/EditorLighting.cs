namespace Acacia.Editor;

/// <summary>Background lighting work owned by the editor's existing job service.</summary>
public static class EditorLighting
{
    public static ulong BakeReflections() => EditorApi.Invoke<ulong>(EditorRoutes.AUTHORING_LIGHTING_BAKE_REFLECTIONS);

    public static ulong BakeScene(string? profilePath = null) =>
        profilePath is null
            ? EditorApi.Invoke<ulong>(EditorRoutes.AUTHORING_LIGHTING_BAKE_SCENE)
            : EditorApi.Invoke<ulong>(
                EditorRoutes.AUTHORING_LIGHTING_BAKE_SCENE,
                EditorApi.Arg("profile", profilePath)
            );

    public static void Cancel(ulong jobId) =>
        EditorApi.Invoke(EditorRoutes.DIAGNOSTICS_JOBS_CANCEL, EditorApi.Arg("id", jobId));
}
