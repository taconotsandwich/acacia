namespace Acacia.Engine.Serialization;

/// <summary>
/// A value tree that does not fit its C# type, or a C# value the tree cannot hold. The
/// message is <c>path: detail</c>, where the path names the field from the root:
/// <c>actions[2].damageType</c>, <c>costs["iron"]</c>.
/// </summary>
internal sealed class TreeValueException : FormatException
{
    public TreeValueException(string path, string detail, Exception? innerException = null)
        : base(path.Length == 0 ? detail : $"{path}: {detail}", innerException)
    {
        Path = path;
        Detail = detail;
    }

    /// <summary>The field path from the root, empty for the root itself.</summary>
    public string Path { get; }

    /// <summary>What is wrong with the value at <see cref="Path"/>.</summary>
    public string Detail { get; }

    /// <summary>
    /// A stored enum name that is not a member, reached through collection elements only, so
    /// an <see cref="IUpgradable"/> type can leave the field holding it for its upgrade.
    /// </summary>
    internal bool UnknownEnumName { get; private init; }

    /// <summary>
    /// Wraps <paramref name="error"/> as the failure of the value at <paramref name="segment"/>:
    /// a field name (<paramref name="field"/>), <c>[2]</c> or <c>["key"]</c>. A tree error
    /// already carrying a path gets the segment in front of it. An unknown enum name stays
    /// marked through an element; a field ends the mark, because the field's own type decided.
    /// </summary>
    internal static TreeValueException At(Exception error, string segment, bool field = false) =>
        error is TreeValueException tree
            ? new TreeValueException(Join(segment, tree.Path), tree.Detail, tree.InnerException ?? tree)
            {
                UnknownEnumName = !field && tree.UnknownEnumName,
            }
            : new TreeValueException(segment, error.Message, error)
            {
                UnknownEnumName = !field && error is UnknownEnumNameException,
            };

    /// <summary>
    /// True when <paramref name="error"/> is a stored enum name that is not a member, or such an element.
    /// </summary>
    internal static bool IsUnknownEnumName(Exception error) =>
        error is UnknownEnumNameException or TreeValueException { UnknownEnumName: true };

    private static string Join(string segment, string path) =>
        path.Length == 0 ? segment
        : path[0] == '[' ? segment + path
        : segment + "." + path;
}
