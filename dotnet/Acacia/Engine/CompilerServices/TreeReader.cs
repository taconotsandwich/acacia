using System.ComponentModel;
using System.Diagnostics.CodeAnalysis;
using System.Globalization;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.CompilerServices;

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
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public sealed class TreeReader
{
    internal const int DefaultVersion = 0;

    /// <summary>The key that names a <c>[Reference]</c> object's implementation in a data asset.</summary>
    internal const string DataTypeKey = "type";

    private readonly ReferenceGraph _graph;

    /// <summary>
    /// A read of the tree <paramref name="root"/>, where a <c>$ref</c> may name an object stored anywhere in it.
    /// </summary>
    internal TreeReader(TreeLoadMode mode, Dictionary<string, object> root, bool dataAsset = false)
        : this(mode, dataAsset, new ReferenceGraph(root)) { }

    private TreeReader(TreeLoadMode mode, bool dataAsset, ReferenceGraph graph)
    {
        Mode = mode;
        DataAsset = dataAsset;
        _graph = graph;
    }

    public TreeLoadMode Mode { get; }

    /// <summary>
    /// A data-asset read: a <c>[Reference]</c> object names its implementation with
    /// <c>type</c>, by short or canonical name, and the tree holds no <c>$id</c> or <c>$ref</c>.
    /// </summary>
    public bool DataAsset { get; }

    /// <summary>A value error: the rule-breaking exceptions a leaf decoding throws.</summary>
    public static bool IsValueError(Exception error) => error is FormatException or OverflowException;

    /// <summary>
    /// Runs <see cref="ISerializationCallbacks.OnAfterLoad"/> on a value whose fields are filled, in place.
    /// </summary>
    public static void AfterLoad<T>(ref T value)
        where T : ISerializationCallbacks => value.OnAfterLoad();

    /// <summary>
    /// Runs <see cref="IUpgradable.Upgrade"/> on a value whose known fields are filled, in place,
    /// with every key of its <paramref name="table"/>. <paramref name="reference"/> marks a
    /// <c>[Reference]</c> object; <paramref name="readers"/> are the generated readers of the
    /// assembly that emitted the codec.
    /// </summary>
    public void Upgrade<T>(
        ref T value,
        int fromVersion,
        Dictionary<string, object> table,
        bool reference,
        StoredValueReaders readers
    )
        where T : IUpgradable => value.Upgrade(fromVersion, new StoredFields(table, this, readers, reference));

    /// <summary>
    /// The version a type's <paramref name="table"/> was stored at: its <c>$version</c>, or the default
    /// when none is stored. A version that is not a non-negative integer, or one newer than
    /// <paramref name="current"/>, fails a strict read at <c>$version</c>; a lenient read
    /// returns false, and the value keeps what it held.
    /// </summary>
    public bool Version(Dictionary<string, object> table, int current, out int version)
    {
        version = DefaultVersion;
        if (!table.TryGetValue(TreeWriter.VersionKey, out object? stored))
            return true;
        string? problem = VersionProblem(stored, current, out version);
        if (problem is null)
            return true;
        return Mode == TreeLoadMode.Lenient ? false : throw new TreeValueException(TreeWriter.VersionKey, problem);
    }

    /// <summary>
    /// The field <paramref name="name"/> could not be read. Strict throws with its path;
    /// lenient returns, so the field keeps its value.
    /// </summary>
    public void Field(Exception error, string name)
    {
        if (Mode == TreeLoadMode.Strict)
            throw TreeValueException.At(error, name, field: true);
    }

    /// <summary>
    /// A field of an <see cref="IUpgradable"/> type could not be read. A stored enum name that is
    /// not a member, alone or inside a collection, leaves the field as it was, for
    /// <see cref="IUpgradable.Upgrade"/> to read; any other error is handled as by <see cref="Field"/>.
    /// </summary>
    public void UpgradableField(Exception error, string name)
    {
        if (!TreeValueException.IsUnknownEnumName(error))
            Field(error, name);
    }

    /// <summary>
    /// The element at <paramref name="segment"/> could not be read: the exception to throw,
    /// which fails the field that holds it.
    /// </summary>
    public Exception Element(Exception error, string segment) =>
        Mode == TreeLoadMode.Strict ? TreeValueException.At(error, segment) : error;

    /// <summary>
    /// Ends an object's table. <paramref name="found"/> counts the keys the read used; any
    /// other key is unknown, an error in strict mode and dropped in lenient mode, except
    /// <c>$version</c>, which <see cref="Version"/> has read.
    /// <paramref name="reference"/> marks a <c>[Reference]</c> object, whose <c>$id</c> and
    /// <c>$type</c> keys, or <c>type</c> key in a data asset, are counted in <paramref name="found"/>.
    /// </summary>
    public void EndTable(Dictionary<string, object> table, int found, string[] known, bool reference)
    {
        if (found == table.Count || Mode == TreeLoadMode.Lenient)
            return;
        foreach (string key in table.Keys)
        {
            if (Array.IndexOf(known, key) >= 0)
                continue;
            if (key == TreeWriter.VersionKey)
                continue;
            if (reference && (DataAsset ? key == DataTypeKey : key is TreeWriter.IdKey or TreeWriter.TypeKey))
                continue;
            throw new TreeValueException(key, "unknown key.");
        }
    }

    /// <summary>
    /// Reads <paramref name="node"/> strictly for <see cref="StoredFields.TryGet{T}"/>, sharing this
    /// read's <c>[Reference]</c> objects. A read that fails forgets the objects it registered.
    /// </summary>
    internal T ReadStored<T>(object node, Func<object, TreeReader, T> read)
    {
        int registered = _graph.Count;
        try
        {
            return read(node, new TreeReader(TreeLoadMode.Strict, DataAsset, _graph));
        }
        catch (Exception error) when (IsValueError(error))
        {
            _graph.Rollback(registered);
            throw;
        }
    }

    private static string? VersionProblem(object stored, int current, out int version)
    {
        version = DefaultVersion;
        if (stored is not long number || number < DefaultVersion)
            return $"Expected a non-negative integer, found {Kind(stored)}.";
        if (number > current)
            return $"version {number.ToString(CultureInfo.InvariantCulture)} is newer than "
                + $"{current.ToString(CultureInfo.InvariantCulture)}, the newest this build reads.";
        version = (int)number;
        return null;
    }

    /// <summary>True for <c>{"$null": true}</c>.</summary>
    public static bool IsNull(object value) =>
        value is Dictionary<string, object> { Count: 1 } table
        && table.TryGetValue(TreeWriter.NullKey, out object? flag)
        && flag is true;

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
        long.TryParse(key, NumberStyles.AllowLeadingSign, CultureInfo.InvariantCulture, out long number)
        && number.ToString(CultureInfo.InvariantCulture) == key
            ? number
            : throw new FormatException($"Dictionary key '{key}' is not an integer in canonical decimal form.");

    public static ulong UInt64Key(string key) =>
        ulong.TryParse(key, NumberStyles.None, CultureInfo.InvariantCulture, out ulong number)
        && number.ToString(CultureInfo.InvariantCulture) == key
            ? number
            : throw new FormatException(
                $"Dictionary key '{key}' is not an unsigned integer in canonical decimal form."
            );

    public static TEnum EnumKey<TEnum>(string key)
        where TEnum : struct, Enum => DataValueReader.ToEnum<TEnum>(key);

    /// <summary>
    /// An enum key that may be a member's old name: <paramref name="former"/> as for <see cref="EnumOf{TEnum}"/>.
    /// </summary>
    public static TEnum EnumKey<TEnum>(string key, string[] former)
        where TEnum : struct, Enum => DataValueReader.ToEnum<TEnum>(CurrentMember<TEnum>(key, former));

    /// <summary>
    /// An enum value by the <see cref="DataValueReader.ToEnum{TEnum}"/> rule, or by an old
    /// member name, as declared or in snake_case. <paramref name="former"/> holds each old
    /// name followed by the member's current name; a current name wins over an old one.
    /// </summary>
    public static TEnum EnumOf<TEnum>(object value, string[] former)
        where TEnum : struct, Enum =>
        DataValueReader.ToEnum<TEnum>(value is string name ? CurrentMember<TEnum>(name, former) : value);

    private static string CurrentMember<TEnum>(string name, string[] former)
        where TEnum : struct, Enum
    {
        if (DataValueReader.IsEnumName<TEnum>(name))
            return name;
        for (int i = 0; i < former.Length; i += 2)
        {
            if (DataValueReader.NamesMember(name, former[i]))
                return former[i + 1];
        }
        return name;
    }

    // [Reference] graphs. The first occurrence of an object is a table with `$type`, the
    // canonical name of its runtime type, and `$id`, optional when nothing refers back to it;
    // a later occurrence is `{"$ref": id}`. Ids count in the writer's field order, which an
    // older build may not share, so a `$ref` may come before its `$id` in this build's order.

    /// <summary>
    /// Resolves a <c>[Reference]</c> table that names an object already read: a <c>$ref</c>, or
    /// the first occurrence a <c>$ref</c> before it was read from. False when the table is to be
    /// read; a <c>$ref</c> to an object not read yet sets <paramref name="table"/> to the first
    /// occurrence that holds its <c>$id</c>, anywhere in the tree. An id the tree does not hold,
    /// or an object that is not a <typeparamref name="T"/>, is an error in strict mode and null
    /// in lenient mode. A data asset holds a tree, so there a <c>$ref</c> or <c>$id</c> key is an error.
    /// </summary>
    public bool TryResolve<T>(ref Dictionary<string, object> table, string contract, out T? target)
        where T : class
    {
        target = null;
        if (DataAsset)
            return RequireTree(table);
        if (!table.TryGetValue(TreeWriter.RefKey, out object? idValue))
        {
            return table.TryGetValue(TreeWriter.IdKey, out object? own)
                && own is long ownId
                && _graph.TryGet(ownId, out object? read, out Dictionary<string, object>? source)
                && ReferenceEquals(source, table)
                && Resolved(read, TreeWriter.IdKey, ownId, contract, out target);
        }
        if (table.Count != 1)
            throw new FormatException("A '$ref' table holds no other keys.");
        long id = DataValueReader.ToInt64(idValue);
        if (_graph.TryGet(id, out object? found, out _))
            return Resolved(found, TreeWriter.RefKey, id, contract, out target);
        if (_graph.Site(id) is { } site)
        {
            table = site;
            return false;
        }
        return Mode == TreeLoadMode.Lenient
            ? true
            : throw new FormatException(
                $"'$ref' {id.ToString(CultureInfo.InvariantCulture)} names no object in the tree."
            );
    }

    private bool Resolved<T>(object found, string key, long id, string contract, out T? target)
        where T : class
    {
        target = found as T;
        if (target is null && Mode == TreeLoadMode.Strict)
            throw new FormatException(
                $"'{key}' {id.ToString(CultureInfo.InvariantCulture)} names a '{found.GetType().FullName}', which is "
                    + $"not a '{contract}'."
            );
        return true;
    }

    /// <summary>
    /// True when <paramref name="node"/> holds a <c>[Reference]</c> object: a <c>$ref</c>, or a
    /// first occurrence, which names its implementation with <c>$type</c>, or <c>type</c> in a data asset.
    /// </summary>
    public bool IsReference(object node) =>
        node is Dictionary<string, object> table
        && (
            DataAsset
                ? table.ContainsKey(DataTypeKey)
                : table.ContainsKey(TreeWriter.RefKey) || table.ContainsKey(TreeWriter.TypeKey)
        );

    /// <summary>
    /// The canonical type name of a <c>[Reference]</c> object's first occurrence. A data asset
    /// names it with <c>type</c>, matched against <paramref name="names"/>: the short and the
    /// canonical name of each implementation, in pairs. A name that matches none is returned
    /// as it is, for <see cref="UnknownType{T}"/> to report.
    /// </summary>
    public string TypeName(Dictionary<string, object> table, string[] names)
    {
        if (!DataAsset)
            return TypeName(table);
        if (!table.TryGetValue(DataTypeKey, out object? value))
            throw new FormatException($"A [Reference] object needs a '{DataTypeKey}' key.");
        if (value is not string name)
            throw new TreeValueException(DataTypeKey, $"Expected a string, found {Kind(value)}.");
        for (int i = 0; i < names.Length; i += 2)
        {
            if (names[i] == name || names[i + 1] == name)
                return names[i + 1];
        }
        return name;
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
        if (!_graph.TryAdd(id, value, table))
            throw new FormatException($"'$id' {id.ToString(CultureInfo.InvariantCulture)} appears twice.");
        return 2;
    }

    /// <summary>
    /// A <c>$type</c> that no implementation of the <c>[Reference]</c> base lists: an error in
    /// strict mode, at the <c>type</c> key in a data asset, and null in lenient mode.
    /// </summary>
    public T? UnknownType<T>(string typeName, string contract)
        where T : class
    {
        if (Mode == TreeLoadMode.Lenient)
            return null;
        string detail = $"'{typeName}' is not a known [Reference] implementation of '{contract}'.";
        throw DataAsset ? new TreeValueException(DataTypeKey, detail) : new FormatException(detail);
    }

    /// <summary>A data asset holds a tree, so a table that shares an object is an error.</summary>
    private static bool RequireTree(Dictionary<string, object> table)
    {
        string? key =
            table.ContainsKey(TreeWriter.RefKey) ? TreeWriter.RefKey
            : table.ContainsKey(TreeWriter.IdKey) ? TreeWriter.IdKey
            : null;
        return key is null
            ? false
            : throw new FormatException(
                $"'{key}' shares an object, but a data asset holds a tree: make the object its own asset and refer to "
                    + "it with AssetRef<T>."
            );
    }

    private static string Kind(object? value) =>
        value switch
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

    /// <summary>
    /// The <c>[Reference]</c> objects of one value-tree read, shared by every reader of that tree:
    /// each object read so far under its <c>$id</c>, with the table it was read from, and, built on
    /// the first <c>$ref</c> that names no object read yet, the table that holds each <c>$id</c>.
    /// </summary>
    private sealed class ReferenceGraph(Dictionary<string, object> root)
    {
        private readonly Dictionary<long, (object Value, Dictionary<string, object> Table)> _objects = new();
        private readonly List<long> _order = new();
        private Dictionary<long, Dictionary<string, object>>? _sites;

        /// <summary>How many objects are registered.</summary>
        public int Count => _order.Count;

        public bool TryGet(
            long id,
            [MaybeNullWhen(false)] out object value,
            [MaybeNullWhen(false)] out Dictionary<string, object> table
        )
        {
            bool found = _objects.TryGetValue(id, out (object Value, Dictionary<string, object> Table) entry);
            (value, table) = entry;
            return found;
        }

        /// <summary>
        /// Registers <paramref name="value"/>, read from <paramref name="table"/>; false when the id is taken.
        /// </summary>
        public bool TryAdd(long id, object value, Dictionary<string, object> table)
        {
            if (!_objects.TryAdd(id, (value, table)))
                return false;
            _order.Add(id);
            return true;
        }

        /// <summary>Forgets the objects registered after the first <paramref name="count"/>.</summary>
        public void Rollback(int count)
        {
            for (int index = _order.Count - 1; index >= count; index--)
                _objects.Remove(_order[index]);
            _order.RemoveRange(count, _order.Count - count);
        }

        /// <summary>
        /// The table anywhere in the tree whose <c>$id</c> is <paramref name="id"/>, or null.
        /// Two tables with one <c>$id</c> are an error.
        /// </summary>
        public Dictionary<string, object>? Site(long id)
        {
            if (_sites is null)
            {
                var sites = new Dictionary<long, Dictionary<string, object>>();
                Collect(root, sites);
                _sites = sites;
            }
            return _sites.TryGetValue(id, out Dictionary<string, object>? site) ? site : null;
        }

        private static void Collect(object node, Dictionary<long, Dictionary<string, object>> sites)
        {
            switch (node)
            {
                case Dictionary<string, object> table:
                    if (
                        table.TryGetValue(TreeWriter.IdKey, out object? id)
                        && id is long number
                        && !sites.TryAdd(number, table)
                    )
                        throw new FormatException(
                            $"'$id' {number.ToString(CultureInfo.InvariantCulture)} appears twice."
                        );
                    foreach (object value in table.Values)
                        Collect(value, sites);
                    break;
                case List<object> items:
                    foreach (object item in items)
                        Collect(item, sites);
                    break;
            }
        }
    }
}
