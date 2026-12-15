using Acacia.Engine.Rendering;

namespace Acacia.Editor.Assets;

/// <summary>
/// One edit of a typed data asset's fields, at a path such as <c>waves[2].delay</c>:
/// a value set from its Inspector text, or an element added to, removed from or
/// moved within an array.
/// </summary>
public sealed record AssetFieldEdit
{
    private AssetFieldEdit(string path, string? value, string? op, int? index, int? to)
    {
        Path = path;
        Value = value;
        Op = op;
        Index = index;
        To = to;
    }

    public string Path { get; }

    public string? Value { get; }

    public string? Op { get; }

    public int? Index { get; }

    public int? To { get; }

    /// <summary>Set the field at <paramref name="path"/> from its Inspector text.</summary>
    public static AssetFieldEdit Set(string path, string value) => new(path, value, null, null, null);

    /// <summary>
    /// Add an element holding its type's defaults at the end of the array at <paramref name="path"/>.
    /// </summary>
    public static AssetFieldEdit Add(string path) => new(path, null, "add", null, null);

    /// <summary>Remove the element at <paramref name="index"/> from the array at <paramref name="path"/>.</summary>
    public static AssetFieldEdit Remove(string path, int index) => new(path, null, "remove", index, null);

    /// <summary>Move an element of the array at <paramref name="path"/> to a new index.</summary>
    public static AssetFieldEdit Move(string path, int from, int to) => new(path, null, "move", from, to);
}
