using System.ComponentModel;
using System.Globalization;
using System.Numerics;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.CompilerServices;

/// <summary>
/// The state of one value-tree write, and the leaf encodings generated tree codecs call.
/// A codec builds the tree as <see cref="Dictionary{TKey, TValue}"/> tables,
/// <see cref="List{T}"/> arrays and boxed <see cref="long"/>, <see cref="double"/>,
/// <see cref="bool"/> and <see cref="string"/> leaves, which <see cref="BinaryValueWriter"/>
/// then encodes as <c>AVAL</c>.
/// </summary>
/// <remarks>
/// Reserved keys start with <c>$</c>, which no C# field name can: <c>{"$null": true}</c> is
/// null, a <c>[Reference]</c> object's first occurrence carries <c>$id</c> and
/// <c>$type</c>, and a later occurrence is <c>{"$ref": id}</c>. A type whose
/// <c>[Version]</c> differs from the default stores it in <c>$version</c>. A dictionary key that
/// starts with <c>$</c> is written with one more <c>$</c> in front.
/// </remarks>
[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class TreeWriter
{
    internal const string NullKey = "$null";
    internal const string IdKey = "$id";
    internal const string TypeKey = "$type";
    internal const string RefKey = "$ref";
    internal const string VersionKey = "$version";

    /// <summary>The deepest object nesting a write follows; a by-value cycle stops here.</summary>
    private const int MaxObjectDepth = BinaryValueReader.MaxDepth;

    private readonly Dictionary<object, long> _ids;
    private readonly bool _dataAsset;
    private int _depth;

    internal TreeWriter(bool dataAsset = false)
    {
        _ids = new Dictionary<object, long>(ReferenceEqualityComparer.Instance);
        _dataAsset = dataAsset;
    }

    /// <summary>A write that starts where <paramref name="current"/> stands: same ids, same mode, same depth.</summary>
    private TreeWriter(TreeWriter current)
    {
        _ids = new Dictionary<object, long>(current._ids, ReferenceEqualityComparer.Instance);
        _dataAsset = current._dataAsset;
        _depth = current._depth;
    }

    /// <summary>
    /// A data-asset write: a <c>[Reference]</c> object carries <c>type</c> instead of <c>$id</c>
    /// and <c>$type</c>, and a shared <c>[Reference]</c> object is an error.
    /// </summary>
    public bool DataAsset => _dataAsset;

    /// <summary>
    /// Runs <see cref="ISerializationCallbacks.OnBeforeSave"/> on the value about to be written, in place.
    /// </summary>
    public static void BeforeSave<T>(ref T value)
        where T : ISerializationCallbacks => value.OnBeforeSave();

    /// <summary>
    /// Starts writing one object's fields; fails past <see cref="BinaryValueReader.MaxDepth"/> levels.
    /// </summary>
    public void Enter()
    {
        if (++_depth > MaxObjectDepth)
            throw new FormatException(
                $"objects nest deeper than {MaxObjectDepth} levels; a by-value class may refer back to itself."
            );
    }

    /// <summary>Ends the object <see cref="Enter"/> started.</summary>
    public void Exit() => _depth--;

    /// <summary>The id of a <c>[Reference]</c> object already written, for a <c>$ref</c>.</summary>
    public bool TryGetId(object value, out long id) => _ids.TryGetValue(value, out id);

    /// <summary>
    /// Gives a <c>[Reference]</c> object its id before its fields are written, so a cycle back to
    /// it becomes a <c>$ref</c>. Ids count from 1 in write order, which is the byte order.
    /// </summary>
    public long AddId(object value)
    {
        long id = _ids.Count + 1;
        _ids.Add(value, id);
        return id;
    }

    /// <summary>
    /// The first occurrence of a <c>[Reference]</c> object: its fields plus <c>$id</c> and
    /// <c>$type</c>, or <c>type</c> in data-asset mode.
    /// </summary>
    public Dictionary<string, object> Identify(Dictionary<string, object> fields, long id, string typeName)
    {
        if (_dataAsset)
        {
            fields.Add(TreeReader.DataTypeKey, typeName);
            return fields;
        }

        fields.Add(IdKey, id);
        fields.Add(TypeKey, typeName);
        return fields;
    }

    /// <summary>
    /// A later occurrence of a <c>[Reference]</c> object: <c>{"$ref": id}</c>, or an error in
    /// data-asset mode because data assets hold trees rather than shared graphs.
    /// </summary>
    public Dictionary<string, object> Reference(long id) =>
        _dataAsset
            ? throw new FormatException(
                "A data asset holds a tree and cannot share a [Reference] object: make the object its own asset "
                    + "and refer to it with AssetRef<T>."
            )
            : new(1) { [RefKey] = id };

    /// <summary>Null, for a reference, a string, a collection or a <see cref="Nullable{T}"/>.</summary>
    public static Dictionary<string, object> Null() => new(1) { [NullKey] = true };

    /// <summary>
    /// Whether a collection value is null: a null reference, or a woven live view whose field
    /// is null. A woven collection field always holds its view, so the field's own null shows
    /// only through the view.
    /// </summary>
    public static bool IsNull(object? value) => value is null or IScriptCollectionView { IsFieldNull: true };

    /// <summary>A value error: the rule-breaking exceptions a leaf encoding or decoding throws.</summary>
    public static bool IsValueError(Exception error) => error is TreeException or FormatException or OverflowException;

    /// <summary>The failure of the value at <paramref name="segment"/>, with its path.</summary>
    public static Exception Fail(Exception error, string segment) => TreeException.At(error, segment);

    public static string Index(int index) => "[" + index.ToString(CultureInfo.InvariantCulture) + "]";

    public static string Key(string encodedKey) =>
        "[\"" + encodedKey.Replace("\"", "\\\"", StringComparison.Ordinal) + "\"]";

    /// <summary>A runtime type that no implementation of the <c>[Reference]</c> base lists.</summary>
    public static FormatException UnknownImplementation(object value, string contract) =>
        new($"'{value.GetType().FullName}' is not a known [Reference] implementation of '{contract}'.");

    /// <summary>
    /// Orders encoded dictionary entries by the UTF-8 bytes of their keys, the order they are written in.
    /// </summary>
    public static void SortByKey<TValue>(List<KeyValuePair<string, TValue>> entries) =>
        entries.Sort(static (left, right) => CompareUtf8(left.Key, right.Key));

    /// <summary>
    /// Orders encoded set elements: null first, then integers by value, then strings by
    /// their UTF-8 bytes. Sets of <c>[Reference]</c> objects use <see cref="OrderReferenceSet"/>.
    /// </summary>
    public static void SortSet(List<object> items) =>
        items.Sort(
            static (left, right) =>
            {
                int rank = Rank(left).CompareTo(Rank(right));
                if (rank != 0)
                    return rank;
                return left switch
                {
                    long number => number.CompareTo((long)right),
                    string text => CompareUtf8(text, (string)right),
                    _ => 0,
                };
            }
        );

    /// <summary>
    /// The elements of a set of <c>[Reference]</c> objects in the order they are written, so
    /// two sets of equal objects write the same bytes whatever order they were added in.
    /// Objects already written come first, by id; the rest follow by the bytes each one
    /// would write next, which runs its <c>OnBeforeSave</c> once more. An object the write
    /// is inside of is a <c>$ref</c> there, so a set in a cycle orders without writing the
    /// cycle again. Equal bytes keep the set's order.
    /// </summary>
    public List<T> OrderReferenceSet<T>(IReadOnlyCollection<T> set, Func<T, TreeWriter, object> write)
    {
        var keyed = new List<(long Id, byte[] Bytes, int Index, T Item)>(set.Count);
        foreach (T item in set)
        {
            int index = keyed.Count;
            keyed.Add(
                item is not null && TryGetId(item, out long id)
                    ? (id, [], index, item)
                    : (long.MaxValue, WrittenNext(item, write, index), index, item)
            );
        }

        keyed.Sort(
            static (left, right) =>
            {
                int order = left.Id.CompareTo(right.Id);
                if (order == 0)
                    order = left.Bytes.AsSpan().SequenceCompareTo(right.Bytes);
                return order != 0 ? order : left.Index.CompareTo(right.Index);
            }
        );
        return keyed.ConvertAll(static entry => entry.Item);
    }

    private byte[] WrittenNext<T>(T item, Func<T, TreeWriter, object> write, int index)
    {
        if (item is null)
            return [];
        object tree;
        try
        {
            tree = write(item, new TreeWriter(this));
        }
        catch (Exception e) when (IsValueError(e))
        {
            throw Fail(e, Index(index));
        }

        return BinaryValueWriter.EncodeTable(new Dictionary<string, object>(1) { ["v"] = tree });
    }

    private static int Rank(object item) =>
        item switch
        {
            long => 1,
            string => 2,
            _ => 0,
        };

    private static int CompareUtf8(string left, string right) =>
        RuntimeReferenceGuards
            .StrictUtf8.GetBytes(left)
            .AsSpan()
            .SequenceCompareTo(RuntimeReferenceGuards.StrictUtf8.GetBytes(right));

    // Dictionary keys are strings: text as is (one more `$` in front of a leading `$`), an
    // enum by its declared name, an integer in canonical decimal.

    public static string KeyOf(string key)
    {
        ArgumentNullException.ThrowIfNull(key);
        return key.StartsWith('$') ? "$" + key : key;
    }

    public static string KeyOf(long key) => key.ToString(CultureInfo.InvariantCulture);

    public static string KeyOf(ulong key) => key.ToString(CultureInfo.InvariantCulture);

    public static string EnumKeyOf<TEnum>(TEnum key)
        where TEnum : struct, Enum => DataValueReader.EnumName(key);

    // Leaf encodings. Integers are i64; a ulong keeps its bit pattern. Floats are f64 and
    // must be finite. A char is a one-char string. A Guid is its "D" text. An enum is its
    // declared name. An AssetRef is its id, or "" when empty.

    public static object Of(bool value) => value;

    public static object Of(long value) => value;

    public static object Of(ulong value) => unchecked((long)value);

    public static object Of(float value) =>
        float.IsFinite(value) ? (double)value : throw new FormatException($"{Describe(value)} is not a finite number.");

    public static object Of(double value) =>
        double.IsFinite(value) ? value : throw new FormatException($"{Describe(value)} is not a finite number.");

    public static object Of(char value) =>
        char.IsSurrogate(value)
            ? throw new FormatException($"U+{(int)value:X4} is a lone surrogate, not a character.")
            : value.ToString();

    public static object Of(string? value) => value is null ? Null() : value;

    public static object Of(Guid value) => value.ToString("D");

    public static object OfEnum<TEnum>(TEnum value)
        where TEnum : struct, Enum => DataValueReader.EnumName(value);

    public static object Of<TAsset>(AssetRef<TAsset> value)
        where TAsset : Asset => value.IsEmpty ? string.Empty : value.Id.Value.ToString("D");

    public static object Of(Entity value) => unchecked((long)value.Bits);

    public static object Of(Vector2 value) => Floats(value.X, value.Y);

    public static object Of(Vector3 value) => Floats(value.X, value.Y, value.Z);

    public static object Of(Vector4 value) => Floats(value.X, value.Y, value.Z, value.W);

    /// <summary>
    /// A quaternion as <c>[x, y, z, w]</c>. The all-zero quaternion, an unset field, is
    /// written as identity. Reading normalises the rest, so any other one it could not
    /// normalise fails here instead of writing a tree that does not load.
    /// </summary>
    public static object Of(Quaternion value) =>
        value == default ? Floats(0f, 0f, 0f, 1f)
        : DataValueReader.HoldsRotation(value) ? Floats(value.X, value.Y, value.Z, value.W)
        : throw new FormatException("a rotation must be a non-zero quaternion with a finite length.");

    /// <summary>A matrix as 16 floats, row by row.</summary>
    public static object Of(Matrix4x4 value) =>
        Floats(
            value.M11,
            value.M12,
            value.M13,
            value.M14,
            value.M21,
            value.M22,
            value.M23,
            value.M24,
            value.M31,
            value.M32,
            value.M33,
            value.M34,
            value.M41,
            value.M42,
            value.M43,
            value.M44
        );

    public static object Of(Color value) => Floats(value.R, value.G, value.B, value.A);

    public static object Of(Color32 value) => Integers(value.R, value.G, value.B, value.A);

    /// <summary>A rectangle as <c>[x, y, width, height]</c>.</summary>
    public static object Of(Rect value) => Floats(value.X, value.Y, value.Width, value.Height);

    /// <summary>A rectangle as <c>[x, y, width, height]</c>.</summary>
    public static object Of(RectInt value) => Integers(value.Position.X, value.Position.Y, value.Size.X, value.Size.Y);

    /// <summary>A range as <c>[start, length]</c>.</summary>
    public static object Of(RangeInt value) => Integers(value.Start, value.Length);

    public static object Of(Vector2Int value) => Integers(value.X, value.Y);

    public static object Of(Vector3Int value) => Integers(value.X, value.Y, value.Z);

    private static List<object> Floats(params ReadOnlySpan<float> values)
    {
        var items = new List<object>(values.Length);
        foreach (float value in values)
            items.Add(Of(value));
        return items;
    }

    private static List<object> Integers(params ReadOnlySpan<long> values)
    {
        var items = new List<object>(values.Length);
        foreach (long value in values)
            items.Add(value);
        return items;
    }

    private static string Describe(double value) => value.ToString("R", CultureInfo.InvariantCulture);
}
