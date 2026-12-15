namespace Acacia.Editor.Settings;

/// <summary>
/// Declares a <see cref="SettingsPage"/> subclass as a page of the settings
/// window. The generated declaration table lists it, so the editor knows the
/// page without running the assembly's code.
/// </summary>
[AttributeUsage(AttributeTargets.Class, AllowMultiple = false, Inherited = false)]
public sealed class SettingsPageAttribute : Attribute
{
    public SettingsPageAttribute(string path) => Path = path;

    /// <summary>Slash-separated path the settings window lists the page under, as in "Project/Acme".</summary>
    public string Path { get; }

    /// <summary>Where the page's values are stored.</summary>
    public SettingsScope Scope { get; set; } = SettingsScope.Project;

    /// <summary>Words the settings window's search matches besides the path.</summary>
    public string[] Keywords { get; set; } = Array.Empty<string>();
}
