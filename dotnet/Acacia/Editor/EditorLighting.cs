namespace Acacia.Editor;

/// <summary>Background lighting work owned by the editor's existing job service.</summary>
public static class EditorLighting
{
    public static EditorJobStart BakeReflections() =>
        EditorApi.Invoke<EditorJobStart>(RouteIds.EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS);

    public static EditorJobStart BakeScene(string? profilePath = null) =>
        profilePath is null
            ? EditorApi.Invoke<EditorJobStart>(RouteIds.PROJECT_LIGHTING_BAKE)
            : EditorApi.Invoke<EditorJobStart>(RouteIds.PROJECT_LIGHTING_BAKE, EditorApi.Arg("profile", profilePath));
}
