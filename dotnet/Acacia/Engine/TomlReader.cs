using System.ComponentModel;
using System.Globalization;

namespace Acacia.Engine;

/// <summary>
/// Minimal TOML parser for the subset used by .acaciadata files: root-level <c>key = value</c>
/// pairs plus nested <c>[table]</c> and <c>[[array-of-tables]]</c> sections.
/// </summary>
/// <remarks>
/// <para>
/// Root-level keys (which in TOML always precede the first table header) carry the top-level
/// <c>type</c> envelope and any flat scalar/array fields. A <c>[table]</c> header opens a nested
/// section that parses into a child <see cref="Dictionary{TKey,TValue}"/>; a <c>[[array]]</c>
/// header appends a child dictionary to a <see cref="List{T}"/> under that key, so repeated
/// <c>[[blocks]]</c> sections accumulate into an array of tables. Dotted headers
/// (<c>[parent.child]</c>) walk into nested dictionaries. The source-generated data-asset loader
/// binds a <c>[table]</c> to a nested plain-class field and a <c>[[array]]</c> to an array/list of
/// such classes.
/// </para>
/// <para>
/// Asset types parsed natively (for example <c>InputActionMapAsset</c>) carry no bindable managed
/// fields, so their table structure is parsed here but simply left unbound; the native loader
/// re-parses the raw TOML itself.
/// </para>
/// </remarks>
[EditorBrowsable(EditorBrowsableState.Never)]
public static class TomlReader
{
    /// <summary>Parses a TOML string into a type name and a (possibly nested) field dictionary.</summary>
    public static (string typeName, Dictionary<string, object> fields) Parse(string toml)
    {
        ArgumentNullException.ThrowIfNull(toml);

        var root = new Dictionary<string, object>(StringComparer.Ordinal);
        string? typeName = null;

        // The dictionary the current key=value pairs land in. Starts at the root and is
        // re-pointed by each table header to the section that header opens.
        var section = root;

        foreach (var rawLine in toml.Split('\n'))
        {
            var line = rawLine.Trim();
            if (line.Length == 0 || line[0] == '#')
                continue;

            if (line[0] == '[')
            {
                section = OpenSection(root, line);
                continue;
            }

            var eqIndex = line.IndexOf('=');
            if (eqIndex < 0)
                throw new FormatException($"Malformed TOML line (missing '='): {line}");

            var key = line[..eqIndex].Trim();
            var value = line[(eqIndex + 1)..].Trim();
            RequireKey(key);

            // The root-level `type` key is the asset-type envelope. A `type` key inside a table is
            // an ordinary nested field (e.g. an input action's value type) and stays in its section.
            if (key == "type" && ReferenceEquals(section, root))
            {
                if (typeName is not null)
                    throw new FormatException("TOML contains duplicate 'type' keys.");
                typeName = ParseString(value);
                RuntimeReferenceGuards.RequireName(typeName, nameof(typeName));
                continue;
            }

            if (!section.TryAdd(key, ParseValue(value)))
                throw new FormatException($"TOML contains duplicate key '{key}'.");
        }

        if (typeName == null)
            throw new FormatException("TOML is missing required 'type' key.");

        return (typeName, root);
    }

    /// <summary>
    /// Resolves a table header line into the dictionary its key=value pairs accumulate into.
    /// <c>[a.b]</c> opens (or re-enters) the nested table <c>b</c> under table <c>a</c>;
    /// <c>[[a.b]]</c> appends a fresh table to the array <c>b</c> under <c>a</c>.
    /// </summary>
    private static Dictionary<string, object> OpenSection(Dictionary<string, object> root, string headerLine)
    {
        bool isArray = headerLine.StartsWith("[[", StringComparison.Ordinal);
        var open = isArray ? "[[" : "[";
        var close = isArray ? "]]" : "]";

        if (!headerLine.StartsWith(open, StringComparison.Ordinal) ||
            !headerLine.EndsWith(close, StringComparison.Ordinal) ||
            headerLine.Length <= open.Length + close.Length)
        {
            throw new FormatException($"Malformed TOML table header: {headerLine}");
        }

        var path = headerLine[open.Length..^close.Length].Trim();
        if (path.Length == 0)
            throw new FormatException($"Empty TOML table header: {headerLine}");

        var segments = path.Split('.');
        var parent = root;

        // Walk every segment but the last as plain nested tables.
        for (int i = 0; i < segments.Length - 1; i++)
            parent = DescendTable(parent, segments[i].Trim(), headerLine);

        var leaf = segments[^1].Trim();
        RequireKey(leaf);

        if (isArray)
        {
            if (!parent.TryGetValue(leaf, out var existing))
            {
                var list = new List<object>();
                parent[leaf] = list;
                var entry = new Dictionary<string, object>(StringComparer.Ordinal);
                list.Add(entry);
                return entry;
            }

            if (existing is not List<object> array)
                throw new FormatException($"TOML key '{leaf}' is both a value and an array-of-tables.");

            var next = new Dictionary<string, object>(StringComparer.Ordinal);
            array.Add(next);
            return next;
        }

        return DescendTable(parent, leaf, headerLine);
    }

    /// <summary>
    /// Returns the nested table under <paramref name="key"/>, creating it if absent. When
    /// <paramref name="key"/> is an array-of-tables already opened by a prior <c>[[key]]</c>
    /// header, a sub-table path walks into the array's most recently appended element -- the TOML
    /// rule that <c>[a.b.c]</c> after <c>[[a.b]]</c> targets <c>c</c> inside the last <c>b</c>
    /// entry (e.g. an input action's composite <c>[parts]</c> table under its <c>[[bindings]]</c>).
    /// </summary>
    private static Dictionary<string, object> DescendTable(
        Dictionary<string, object> parent, string key, string headerLine)
    {
        RequireKey(key);
        if (parent.TryGetValue(key, out var existing))
        {
            if (existing is Dictionary<string, object> table)
                return table;
            if (existing is List<object> { Count: > 0 } array &&
                array[^1] is Dictionary<string, object> last)
            {
                return last;
            }
            throw new FormatException($"TOML table header '{headerLine}' conflicts with key '{key}'.");
        }

        var created = new Dictionary<string, object>(StringComparer.Ordinal);
        parent[key] = created;
        return created;
    }

    private static object ParseValue(string value)
    {
        if (value.Length == 0)
            throw new FormatException("Empty value.");

        if (value[0] == '"')
            return ParseString(value);

        if (value == "true")
            return true;

        if (value == "false")
            return false;

        if (value[0] == '[')
            return ParseArray(value);

        return ParseNumber(value);
    }

    private static string ParseString(string value)
    {
        if (value.Length < 2 || value[0] != '"')
            throw new FormatException($"Expected quoted string: {value}");

        var sb = new System.Text.StringBuilder();
        var i = 1;
        while (i < value.Length)
        {
            var ch = value[i];
            if (ch == '"')
            {
                if (value[(i + 1)..].Trim().Length != 0)
                    throw new FormatException($"Unexpected characters after string: {value}");
                return sb.ToString();
            }

            if (ch == '\\')
            {
                i++;
                if (i >= value.Length)
                    throw new FormatException("Unterminated escape sequence.");

                sb.Append(value[i] switch
                {
                    'n' => '\n',
                    't' => '\t',
                    '\\' => '\\',
                    '"' => '"',
                    _ => throw new FormatException($"Unknown escape: \\{value[i]}")
                });
            }
            else
            {
                sb.Append(ch);
            }

            i++;
        }

        throw new FormatException($"Unterminated string: {value}");
    }

    private static object ParseNumber(string value)
    {
        if (value.Contains('.') || value.Contains('e') || value.Contains('E'))
        {
            if (double.TryParse(value, NumberStyles.Float, CultureInfo.InvariantCulture, out var d))
            {
                if (!double.IsFinite(d))
                    throw new FormatException($"Invalid non-finite float: {value}");
                return d;
            }

            throw new FormatException($"Invalid float: {value}");
        }

        if (long.TryParse(value, NumberStyles.Integer, CultureInfo.InvariantCulture, out var l))
            return l;

        throw new FormatException($"Invalid integer: {value}");
    }

    private static List<object> ParseArray(string value)
    {
        if (value.Length < 2 || value[0] != '[' || value[^1] != ']')
            throw new FormatException($"Malformed array: {value}");

        var inner = value[1..^1].Trim();
        var items = new List<object>();

        if (inner.Length == 0)
            return items;

        foreach (var element in SplitArrayElements(inner))
        {
            var trimmed = element.Trim();
            if (trimmed.Length == 0)
                throw new FormatException($"Malformed array element in: {value}");
            items.Add(ParseValue(trimmed));
        }

        return items;
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector2"/>.</summary>
    public static System.Numerics.Vector2 ToVector2(object value)
    {
        var list = RequireArray(value, 2, nameof(ToVector2));
        var result = new System.Numerics.Vector2(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"));
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToVector2));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector3"/>.</summary>
    public static System.Numerics.Vector3 ToVector3(object value)
    {
        var list = RequireArray(value, 3, nameof(ToVector3));
        var result = new System.Numerics.Vector3(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "z"));
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToVector3));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Vector4"/>.</summary>
    public static System.Numerics.Vector4 ToVector4(object value)
    {
        var list = RequireArray(value, 4, nameof(ToVector4));
        var result = new System.Numerics.Vector4(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "z"),
            ToFiniteSingle(list[3], "w"));
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToVector4));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <see cref="System.Numerics.Quaternion"/>.</summary>
    public static System.Numerics.Quaternion ToQuaternion(object value)
    {
        var list = RequireArray(value, 4, nameof(ToQuaternion));
        var result = new System.Numerics.Quaternion(
            ToFiniteSingle(list[0], "x"),
            ToFiniteSingle(list[1], "y"),
            ToFiniteSingle(list[2], "z"),
            ToFiniteSingle(list[3], "w"));
        RuntimeReferenceGuards.RequireFinite(result, nameof(ToQuaternion));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <c>long[]</c>.</summary>
    public static long[] ToLongArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToLongArray));
        var result = new long[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = ToInt64Strict(list[i], i.ToString(CultureInfo.InvariantCulture));
        return result;
    }

    /// <summary>Converts a parsed TOML array to an <c>int[]</c>.</summary>
    public static int[] ToIntArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToIntArray));
        var result = new int[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = checked((int)ToInt64Strict(list[i], i.ToString(CultureInfo.InvariantCulture)));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <c>float[]</c>.</summary>
    public static float[] ToFloatArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToFloatArray));
        var result = new float[list.Count];
        for (int i = 0; i < list.Count; i++)
            result[i] = ToFiniteSingle(list[i], i.ToString(CultureInfo.InvariantCulture));
        return result;
    }

    /// <summary>Converts a parsed TOML array to a <c>string[]</c>.</summary>
    public static string[] ToStringArray(object value)
    {
        var list = RequireArray(value, expectedCount: null, nameof(ToStringArray));
        var result = new string[list.Count];
        for (int i = 0; i < list.Count; i++)
        {
            if (list[i] is not string text)
                throw new FormatException($"Array item {i} must be a string.");
            result[i] = text;
        }
        return result;
    }

    /// <summary>
    /// Returns a parsed <c>[table]</c> section as a field dictionary, for binding to a nested
    /// plain-class field. Throws if the value is not a table (e.g. a scalar was authored where a
    /// table is expected).
    /// </summary>
    public static Dictionary<string, object> ToTable(object value, string name)
    {
        if (value is Dictionary<string, object> table)
            return table;
        throw new FormatException($"Field '{name}' expected a TOML table ([{name}]).");
    }

    /// <summary>
    /// Returns a parsed <c>[[array-of-tables]]</c> section as a list of field dictionaries, for
    /// binding to an array/list of nested plain-class elements. Throws if the value is not an
    /// array-of-tables or any element is not a table.
    /// </summary>
    public static List<Dictionary<string, object>> ToTableArray(object value, string name)
    {
        if (value is not List<object> list)
            throw new FormatException($"Field '{name}' expected an array of TOML tables ([[{name}]]).");

        var result = new List<Dictionary<string, object>>(list.Count);
        for (int i = 0; i < list.Count; i++)
        {
            if (list[i] is not Dictionary<string, object> table)
                throw new FormatException($"Field '{name}' element {i} must be a TOML table ([[{name}]]).");
            result.Add(table);
        }

        return result;
    }

    /// <summary>
    /// Throws if a parsed nested table carries a key the target class does not declare, so a
    /// misspelled or stray field fails loudly rather than binding nothing.
    /// </summary>
    public static void RequireKnownTableKeys(
        Dictionary<string, object> table, string typeName, params string[] known)
    {
        foreach (var key in table.Keys)
        {
            if (Array.IndexOf(known, key) < 0)
                throw new FormatException($"Unknown field '{key}' in TOML table for '{typeName}'.");
        }
    }

    private static void RequireKey(string key)
    {
        RuntimeReferenceGuards.RequireName(key, nameof(key));
        if (key.AsSpan().IndexOfAny('\0', '/', '\\') >= 0)
            throw new FormatException($"Invalid TOML key: {key}");
    }

    private static IEnumerable<string> SplitArrayElements(string inner)
    {
        int start = 0;
        bool inString = false;
        bool escaped = false;
        for (int i = 0; i < inner.Length; i++)
        {
            char ch = inner[i];
            if (inString)
            {
                if (escaped)
                {
                    escaped = false;
                    continue;
                }
                if (ch == '\\')
                {
                    escaped = true;
                    continue;
                }
                if (ch == '"')
                    inString = false;
                continue;
            }

            if (ch == '"')
            {
                inString = true;
                continue;
            }
            if (ch != ',')
                continue;

            yield return inner[start..i];
            start = i + 1;
        }

        if (inString)
            throw new FormatException($"Unterminated string in array: {inner}");
        yield return inner[start..];
    }

    private static List<object> RequireArray(object value, int? expectedCount, string name)
    {
        if (value is not List<object> list)
            throw new FormatException($"{name} expected a TOML array.");
        if (expectedCount.HasValue && list.Count != expectedCount.Value)
            throw new FormatException($"{name} expected {expectedCount.Value} elements, got {list.Count}.");
        return list;
    }

    private static long ToInt64Strict(object value, string label)
    {
        if (value is long number)
            return number;
        throw new FormatException($"Array item {label} must be an integer.");
    }

    private static float ToFiniteSingle(object value, string label)
    {
        float result = value switch
        {
            long integer => integer,
            double number => checked((float)number),
            _ => throw new FormatException($"Array item {label} must be numeric."),
        };
        RuntimeReferenceGuards.RequireFinite(result, label);
        return result;
    }
}
