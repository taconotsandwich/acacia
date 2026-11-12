namespace Acacia.Engine.Serialization;

/// <summary>
/// A value tree that does not fit its C# type, or a C# value the tree cannot hold. The
/// message is <c>path: detail</c>, where the path names the field from the root:
/// <c>actions[2].damageType</c>, <c>costs["iron"]</c>.
/// </summary>
public sealed class TreeValueException : FormatException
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
    /// Wraps <paramref name="error"/> as the failure of the value at <paramref name="segment"/>:
    /// a field name, <c>[2]</c> or <c>["key"]</c>. A tree error already carrying a path gets
    /// the segment in front of it.
    /// </summary>
    internal static TreeValueException At(Exception error, string segment) =>
        error is TreeValueException tree
            ? new TreeValueException(Join(segment, tree.Path), tree.Detail, tree.InnerException ?? tree)
            : new TreeValueException(segment, error.Message, error);

    private static string Join(string segment, string path) =>
        path.Length == 0 ? segment
        : path[0] == '[' ? segment + path
        : segment + "." + path;
}
