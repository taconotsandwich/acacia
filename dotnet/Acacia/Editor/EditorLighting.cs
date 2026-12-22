namespace Acacia.Editor;

/// <summary>Background lighting work owned by the editor's existing job service.</summary>
public static class EditorLighting
{
    public static ulong BakeReflections() => EditorApi.Invoke<ulong>(Routes.EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS);

    public static ulong BakeScene(string? profilePath = null) =>
        profilePath is null
            ? EditorApi.Invoke<ulong>(Routes.PROJECT_LIGHTING_BAKE)
            : EditorApi.Invoke<ulong>(
                Routes.PROJECT_LIGHTING_BAKE,
                EditorApi.Arg("profile", profilePath)
            );

    public static void Cancel(ulong jobId) =>
        EditorApi.Invoke(Routes.EDITOR_SESSION_DIAGNOSTICS_CANCEL_JOB, EditorApi.Arg("id", jobId));
}
