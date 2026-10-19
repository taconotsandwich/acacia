namespace Acacia.Engine;

/// <summary>Gives a script its own icon in the editor.</summary>
/// <remarks>
/// The path names an image in the project, as in
/// <c>"assets/icons/health.png"</c>: it starts with <c>assets/</c>, uses
/// forward slashes, and has no empty, <c>.</c> or <c>..</c> segment; anything
/// else is a compile error. An icon the project does not have is a warning
/// when the editor loads the script, which then shows the default icon.
/// </remarks>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
public sealed class IconAttribute : Attribute
{
    /// <summary>The icon's project asset path.</summary>
    public string AssetPath { get; }

    /// <summary>Gives the script the icon at <paramref name="assetPath"/>.</summary>
    public IconAttribute(string assetPath) => AssetPath = assetPath;
}
