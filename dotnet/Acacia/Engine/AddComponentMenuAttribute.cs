namespace Acacia.Engine;

/// <summary>Places a script in the editor's Add Component menu.</summary>
/// <remarks>
/// The path names a group and then the script's name in the menu, as in
/// <c>"Gameplay/Health"</c>; the group may itself hold <c>/</c>. A path of one
/// segment renames the script within the Scripting group. Every segment must
/// be nonempty and carry no leading or trailing whitespace. A script without
/// this attribute is listed under Scripting by its type name.
/// </remarks>
[AttributeUsage(AttributeTargets.Class, Inherited = false)]
[NoRustTwin("Rust declares no add-component menu attribute.")]
public sealed class AddComponentMenuAttribute : Attribute
{
    /// <summary>The menu path: a group, then the script's name, separated by <c>/</c>.</summary>
    public string Path { get; }

    /// <summary>Where the script sits within its group: lower first, ties broken by name.</summary>
    public int Order { get; init; }

    /// <summary>Places the script at <paramref name="path"/> in the Add Component menu.</summary>
    public AddComponentMenuAttribute(string path) => Path = path;
}
