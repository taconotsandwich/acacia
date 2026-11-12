using System.ComponentModel;
using System.Globalization;

namespace Acacia.Engine.Serialization;

/// <summary>
/// The state of one value-tree read: its <see cref="TreeLoadMode"/> and the <c>[Reference]</c>
/// objects read so far by <c>$id</c>, plus the checks generated tree codecs call.
/// </summary>
/// <remarks>
/// A generated read fills each known field inside its own guard. In
/// <see cref="TreeLoadMode.Strict"/> a bad value fails the read with its path; in
/// <see cref="TreeLoadMode.Lenient"/> the field keeps the value it had. A bad element of a
/// collection fails its whole field.
/// </remarks>
[EditorBrowsable(EditorBrowsableState.Never)]
public sealed class TreeReader
{
    private readonly Dictionary<long, object> _objects = new();

    internal TreeReader(TreeLoadMode mode) => Mode = mode;

    public TreeLoadMode Mode { get; }

    /// <summary>A value error: the rule-breaking exceptions a leaf decoding throws.</summary>
    public static bool IsValueError(Exception error) => error is FormatException or OverflowException;

    /// <summary>Runs <see cref="ISerializationCallbacks.OnAfterLoad"/> on a value whose fields are filled, in place.</summary>
    public static void AfterLoad<T>(ref T value)
        where T : ISerializationCallbacks => value.OnAfterLoad();

    /// <summary>
    /// The field <paramref name="name"/> could not be read. Strict throws with its path;
    /// lenient returns, so the field keeps its value.
    /// </summary>
    public void Field(Exception error, string name)
    {
        if (Mode == TreeLoadMode.Strict)
            throw TreeValueException.At(error, name);
    }

    /// <summary>
    /// The element at <paramref name="segment"/> could not be read: the exception to throw,
    /// which fails the field that holds it.
    /// </summary>
    public Exception Element(Exception error, string segment) =>
        Mode == TreeLoadMode.Strict ? TreeValueException.At(error, segment) : error;

    /// <summary>
    /// Ends an object's table. <paramref name="found"/> counts the keys the read used; any
    /// other key is unknown, an error in strict mode and dropped in lenient mode.
    /// <paramref name="reference"/> marks a <c>[Reference]</c> object, whose <c>$id</c> and
    /// <c>$type</c> keys are counted in <paramref name="found"/>.
    /// </summary>
    public void EndTable(Dictionary<string, object> table, int found, string[] known, bool reference)
    {
        if (found == table.Count || Mode == TreeLoadMode.Lenient)
            return;
        foreach (string key in table.Keys)
        {
            if (Array.IndexOf(known, key) >= 0)
                continue;
            if (reference && key is TreeWriter.IdKey or TreeWriter.TypeKey)
                continue;
            throw new TreeValueException(key, "unknown key.");
        }
    }

    /// <summary>True for <c>{"$null": true}</c>.</summary>
    public static bool IsNull(object value) =>
        value is Dictionary<string, object> { Count: 1 } table &&
        table.TryGetValue(TreeWriter.NullKey, out object? flag) &&
        flag is true;

    public static Dictionary<string, object> TableOf(object value) =>
        value as Dictionary<string, object> ?? throw new FormatException($"Expected a table, found {Kind(value)}.");

    public static List<object> ArrayOf(object value) =>
        value as List<object> ?? throw new FormatException($"Expected an array, found {Kind(value)}.");

    /// <summary>A string field: a string, or null.</summary>
    public static string? StringOf(object value) => IsNull(value) ? null : DataValueReader.ToString(value);

    public static FormatException Duplicate(string segment) => new($"{segment} appears twice.");

    // Dictionary keys, the inverse of TreeWriter.KeyOf.

    public static string StringKey(string key)
    {
        if (!key.StartsWith('$'))
            return key;
        if (key.StartsWith("$$", StringComparison.Ordinal))
            return key[1..];
        throw new FormatException($"Dictionary key '{key}' starts with a single '$', which is reserved.");
    }

    public static long IntegerKey(string key) =>
        long.TryParse(key, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out long number) &&
        number.ToString(CultureInfo.InvariantCulture) == key
            ? number
            : throw new FormatException($"Dictionary key '{key}' is not an integer in canonical decimal form.");

    public static ulong UInt64Key(string key) =>
        ulong.TryParse(key, NumberStyles.None, CultureInfo.InvariantCulture, out ulong number) &&
        number.ToString(CultureInfo.InvariantCulture) == key
            ? number
            : throw new FormatException($"Dictionary key '{key}' is not an unsigned integer in canonical decimal form.");

    public static TEnum EnumKey<TEnum>(string key) where TEnum : struct, Enum => DataValueReader.ToEnum<TEnum>(key);

    // [Reference] graphs. The first occurrence of an object is a table with `$type`, the
    // canonical name of its runtime type, and `$id`, optional when nothing refers back to it;
    // a later occurrence is `{"$ref": id}`.

    /// <summary>
    /// Resolves a <c>$ref</c> table to the object it names. False when the table is not a
    /// <c>$ref</c>. An unknown id, or an object that is not a <typeparamref name="T"/>, is an
    /// error in strict mode and null in lenient mode.
    /// </summary>
    public bool TryResolve<T>(Dictionary<string, object> table, string contract, out T? target) where T : class
    {
        target = null;
        if (!table.TryGetValue(TreeWriter.RefKey, out object? idValue))
            return false;
        if (table.Count != 1)
            throw new FormatException("A '$ref' table holds no other keys.");
        long id = DataValueReader.ToInt64(idValue);
        if (!_objects.TryGetValue(id, out object? found))
            return Mode == TreeLoadMode.Lenient
                ? true
                : throw new FormatException($"'$ref' {id.ToString(CultureInfo.InvariantCulture)} names no object read before it.");
        target = found as T;
        if (target is null && Mode == TreeLoadMode.Strict)
            throw new FormatException(
                $"'$ref' {id.ToString(CultureInfo.InvariantCulture)} names a '{found.GetType().FullName}', which is not a '{contract}'.");
        return true;
    }

    /// <summary>The canonical type name of a <c>[Reference]</c> object's first occurrence.</summary>
    public static string TypeName(Dictionary<string, object> table) =>
        table.TryGetValue(TreeWriter.TypeKey, out object? name)
            ? name as string ?? throw new FormatException($"'$type' expects a string, found {Kind(name)}.")
            : throw new FormatException("A [Reference] object needs a '$type' key.");

    /// <summary>
    /// Records a <c>[Reference]</c> object under its <c>$id</c> before its fields are read, so a
    /// cycle back to it resolves. Returns how many reserved keys the table holds.
    /// </summary>
    public int Register(Dictionary<string, object> table, object value)
    {
        if (!table.TryGetValue(TreeWriter.IdKey, out object? idValue))
            return 1;
        long id = DataValueReader.ToInt64(idValue);
        if (id <= 0)
            throw new FormatException($"'$id' must be positive, found {id.ToString(CultureInfo.InvariantCulture)}.");
        if (!_objects.TryAdd(id, value))
            throw new FormatException($"'$id' {id.ToString(CultureInfo.InvariantCulture)} appears twice.");
        return 2;
    }

    /// <summary>
    /// A <c>$type</c> that no implementation of the <c>[Reference]</c> base lists: an error in
    /// strict mode, null in lenient mode.
    /// </summary>
    public T? UnknownType<T>(string typeName, string contract) where T : class =>
        Mode == TreeLoadMode.Lenient
            ? null
            : throw new FormatException($"'{typeName}' is not a known [Reference] implementation of '{contract}'.");

    private static string Kind(object? value) => value switch
    {
        null => "nothing",
        string => "a string",
        long => "an integer",
        double => "a number",
        bool => "a boolean",
        AvalDatetime => "a datetime",
        List<object> => "an array",
        Dictionary<string, object> => "a table",
        _ => value.GetType().Name,
    };
}
