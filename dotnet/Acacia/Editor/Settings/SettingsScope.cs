namespace Acacia.Editor.Settings;

/// <summary>Where a settings page's values are stored.</summary>
public enum SettingsScope
{
    /// <summary>In the project, shared by everyone who opens it.</summary>
    Project,

    /// <summary>Outside the project, for the current user of this project only.</summary>
    User,
}
