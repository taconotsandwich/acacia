namespace Acacia.Editor;

/// <summary>Background lighting work owned by the editor's existing job service.</summary>
public static class EditorLighting
{
    public static void BakeReflections() => EditorApi.Invoke(RouteIds.EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS);

    public static void BakeScene(string? profilePath = null)
    {
        if (profilePath is null)
            EditorApi.Invoke(RouteIds.PROJECT_LIGHTING_BAKE);
        else
            EditorApi.Invoke(RouteIds.PROJECT_LIGHTING_BAKE, EditorApi.Arg("profile", profilePath));
    }
}
