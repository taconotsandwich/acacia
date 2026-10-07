#if ACACIA_EDITOR
using Tomlyn;
using Tomlyn.Model;

namespace Acacia.Engine.Timeline;

/// <summary>
/// TOML text parser for the inline timeline schema. Built on Tomlyn, the standard .NET TOML
/// library, so the full v1.1 specification is supported (inline tables, multi-line strings,
/// hex/oct/bin integers, dates, underscored numbers, literal strings).
/// </summary>
/// <remarks>
/// <para>
/// The output dictionary mirrors the on-disk TOML structure: nested tables become nested
/// <see cref="Dictionary{TKey, TValue}"/>s, arrays of tables become <see cref="List{T}"/>s of
/// nested dictionaries, scalars come through as the obvious .NET types (<c>long</c>,
/// <c>double</c>, <c>bool</c>, <c>string</c>). Date and time values pass through as
/// <see cref="DateTime"/> / <see cref="DateTimeOffset"/>; the loader only reads numeric and
/// string fields, so dates are accepted but never interpreted.
/// </para>
/// <para>
/// Spec: the design notes section 10.
/// </para>
/// </remarks>
public static class TimelineTomlText
{
    /// <summary>Parse <paramref name="toml"/> into a nested dictionary representation.</summary>
    /// <exception cref="FormatException">
    /// Any TOML syntax error reported by Tomlyn is wrapped as <see cref="FormatException"/> so
    /// callers see a uniform exception type regardless of the underlying parser.
    /// </exception>
    public static Dictionary<string, object?> Parse(string toml)
    {
        ArgumentNullException.ThrowIfNull(toml);

        TomlTable model;
        try
        {
            model = TomlSerializer.Deserialize<TomlTable>(toml)!;
        }
        catch (TomlException ex)
        {
            throw new FormatException($"timeline TOML: parse failed: {ex.Message}", ex);
        }

        return (Dictionary<string, object?>)Normalize(model)!;
    }

    /// <summary>
    /// Parse a timeline TOML string and immediately construct the <see cref="TimelineDefinition"/>.
    /// The <paramref name="sectionPath"/> identifies which sub-table to treat as the
    /// timeline root, defaulting to <c>"timeline"</c> for the node-TOML embedding.
    /// </summary>
    public static TimelineDefinition LoadAsset(string toml, string sectionPath = "timeline")
    {
        var root = Parse(toml);
        if (!TryNavigate(root, sectionPath, out var section)
            || section is not Dictionary<string, object?> dict)
        {
            throw new FormatException(
                $"timeline TOML: section '[{sectionPath}]' is missing or not a table");
        }
        return TimelineTomlLoader.Load(dict);
    }

    // -----------------------------------------------------------------
    // AST normalization: Tomlyn types -> plain BCL types the loader expects
    // -----------------------------------------------------------------

    private static object? Normalize(object? value) => value switch
    {
        null => null,
        TomlTable table => NormalizeTable(table),
        TomlArray array => NormalizeArray(array),
        TomlTableArray tableArray => NormalizeTableArray(tableArray),
        _ => value,
    };

    private static Dictionary<string, object?> NormalizeTable(TomlTable table)
    {
        var dict = new Dictionary<string, object?>(table.Count);
        foreach (var (key, raw) in table)
            dict[key] = Normalize(raw);
        return dict;
    }

    private static List<object?> NormalizeArray(TomlArray array)
    {
        var list = new List<object?>(array.Count);
        foreach (var element in array)
            list.Add(Normalize(element));
        return list;
    }

    private static List<object?> NormalizeTableArray(TomlTableArray array)
    {
        var list = new List<object?>(array.Count);
        foreach (var element in array)
            list.Add(Normalize(element));
        return list;
    }

    // -----------------------------------------------------------------
    // Section lookup
    // -----------------------------------------------------------------

    private static bool TryNavigate(
        Dictionary<string, object?> root, string dottedPath, out object? value)
    {
        object? current = root;
        foreach (var segment in dottedPath.Split('.',
                     StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            if (current is Dictionary<string, object?> dict && dict.TryGetValue(segment, out var next))
            {
                current = next;
            }
            else
            {
                value = null;
                return false;
            }
        }
        value = current;
        return true;
    }
}
#endif
