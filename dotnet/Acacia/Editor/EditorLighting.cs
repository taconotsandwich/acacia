namespace Acacia.Editor;

/// <summary>Background lighting work owned by the editor's existing job service.</summary>
public static class EditorLighting
{
    public static ulong BakeReflections() =>
        EditorApi.Invoke<ulong>(EditorRoutes.LIGHTING_BAKE_REFLECTIONS);

    public static void Cancel(ulong jobId) =>
        EditorApi.Invoke(EditorRoutes.SESSION_JOBS_CANCEL, EditorApi.Arg("id", jobId));
}
