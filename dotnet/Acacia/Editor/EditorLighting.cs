using Acacia.Editor.Assets;
using Acacia.Engine;

namespace Acacia.Editor;

/// <summary>Background lighting work owned by the editor's existing job service.</summary>
public static class EditorLighting
{
    public static EditorJobStart BakeReflections() =>
        EditorApi.Invoke<EditorJobStart>(RouteIds.EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS);

    /// <summary>
    /// Bake the open world with the settings of <paramref name="profile"/>, a
    /// <see cref="LightingBakeProfileAsset"/>, or the engine's own without one.
    /// </summary>
    public static EditorJobStart BakeScene(AssetId? profile = null) =>
        profile is { } asset
            ? EditorApi.Invoke<EditorJobStart>(
                RouteIds.PROJECT_LIGHTING_BAKE,
                EditorApi.Arg("profile", EditorAssets.GetPath(asset))
            )
            : EditorApi.Invoke<EditorJobStart>(RouteIds.PROJECT_LIGHTING_BAKE);
}
