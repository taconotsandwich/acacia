namespace Acacia.Editor.Settings;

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
