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
/// the declared keywords. Selecting the page builds its GUI in the page area;
/// selecting another page, leaving Project Settings or unloading the code
/// deactivates it.
/// </summary>
public abstract class SettingsPage
{
    /// <summary>
    /// Builds the page's GUI each time the page is shown. <paramref name="gui"/>
    /// is new for every showing.
    /// </summary>
    protected virtual void CreateGUI(EditorGui gui)
    {
    }

    /// <summary>Runs when the shown page is left, before its GUI is dropped.</summary>
    protected virtual void OnDeactivate()
    {
    }

    /// <summary>
    /// The value of a project-settings field, <c>&lt;category&gt;/&lt;field&gt;</c>,
    /// as its Inspector row shows it.
    /// </summary>
    protected string GetValue(string field)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(field);
        return EditorApi.Invoke<string>(EditorRoutes.SETTINGS_SETTINGS_PAGE_VALUE, EditorApi.Arg("field", field));
    }

    /// <summary>
    /// Sets a project-settings field as editing its Inspector row does: the
    /// value is checked against the field's type, saved to the category's
    /// settings file and undoable.
    /// </summary>
    protected void SetValue(string field, string value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(field);
        ArgumentNullException.ThrowIfNull(value);
        EditorApi.Invoke<string>(
            EditorRoutes.SETTINGS_SETTINGS_PAGE_VALUE,
            EditorApi.Arg("field", field),
            EditorApi.Arg("value", value));
    }

    internal void BuildGUI(EditorGui gui) => CreateGUI(gui);

    internal void Deactivate() => OnDeactivate();
}
