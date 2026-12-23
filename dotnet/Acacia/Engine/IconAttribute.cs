namespace Acacia.Engine;

/// <summary>Gives a script its own icon in the editor.</summary>
/// <remarks>
/// Use an editor icon name, as in <c>"editor:camera"</c>, or an image in the
/// project, as in <c>"assets/icons/health.png"</c>: it starts with <c>assets/</c>, uses
/// forward slashes, and has no empty, <c>.</c> or <c>..</c> segment; anything
/// else is a compile error. An icon the project does not have is a warning
/// when the editor loads the script, which then shows the default icon.
/// </remarks>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
[NoRustTwin("Rust spells this as the icon argument of the script attribute.")]
public sealed class IconAttribute : Attribute
{
    /// <summary>The editor icon name or project asset path.</summary>
    public string Icon { get; }

    /// <summary>Gives the script <paramref name="icon"/>.</summary>
    public IconAttribute(string icon) => Icon = icon;
}
