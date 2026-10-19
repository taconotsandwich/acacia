namespace Acacia.Editor.Settings;

/// <summary>Where a settings page's values are stored.</summary>
public enum SettingsScope
{
    /// <summary>In the project, shared by everyone who opens it.</summary>
    Project,

    /// <summary>Outside the project, for the current user of this project only.</summary>
    User,
}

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

public sealed record SettingsPageDescriptor(
    string Path,
    SettingsScope Scope,
    IReadOnlyList<string> Keywords);

/// <summary>
/// Base class for the pages of the settings window. The window lists every
/// declared page under its path and matches its search against the path and
/// the declared keywords.
/// </summary>
public abstract class SettingsPage
{
}
