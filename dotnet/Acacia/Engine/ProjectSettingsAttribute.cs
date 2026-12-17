namespace Acacia.Engine;

/// <summary>Registers a class as a named project settings section.</summary>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
[NoRustTwin("Rust declares no project settings attribute.")]
public sealed class ProjectSettingsAttribute : Attribute
{
    /// <summary>Display name for the settings section.</summary>
    public string Name { get; }

    /// <summary>Creates a project settings attribute with the specified section name.</summary>
    public ProjectSettingsAttribute(string name) => Name = name;
}
