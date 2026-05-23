using System.Globalization;
using System.Text;

namespace Acacia.Engine.Timeline;

/// <summary>
/// Minimal TOML parser for the inline timeline schema -- adds nested-table and array-of-tables
/// support that the engine's flat <c>TomlReader</c> does not cover. Output is a
/// <see cref="Dictionary{TKey,TValue}"/> hierarchy that <see cref="TimelineTomlLoader.Load"/>
/// can consume directly.
/// </summary>
/// <remarks>
/// <para>
/// Supports the subset spec section 10 actually uses:
/// </para>
/// <list type="bullet">
/// <item><description><c>[a.b.c]</c> table headers, with dotted-path nesting.</description></item>
/// <item><description><c>[[a.b]]</c> array-of-table headers; subsequent key=value lines go
/// into a new element of the array.</description></item>
/// <item><description><c>key = value</c> assignment with value being: integer, float, string
/// (double-quoted), boolean (<c>true</c>/<c>false</c>), or array of those.</description></item>
/// <item><description>Line comments starting with <c>#</c> and blank lines.</description></item>
/// </list>
/// <para>
/// Out of scope (intentionally): inline tables <c>{ k = v }</c>, multi-line strings, hex/oct/
/// bin integers, dates, exponents in non-standard form. If the timeline schema grows to need
/// any of those, swap this parser for Tomlyn rather than extending it.
/// </para>
/// </remarks>
public static class TimelineTomlText
{
    /// <summary>Parse <paramref name="toml"/> into a nested dictionary representation.</summary>
    /// <exception cref="FormatException">Any malformed line aborts the parse with a line number.</exception>
    public static Dictionary<string, object?> Parse(string toml)
    {
        ArgumentNullException.ThrowIfNull(toml);
        var root = new Dictionary<string, object?>();
        Dictionary<string, object?> currentTable = root;

        var lines = toml.Split('\n');
        for (int lineNumber = 0; lineNumber < lines.Length; lineNumber++)
        {
            string line = StripComment(lines[lineNumber]).Trim();
            if (line.Length == 0) continue;

            if (line[0] == '[' && line.Length > 1 && line[1] == '[')
            {
                if (!line.EndsWith("]]"))
                    throw new FormatException($"line {lineNumber + 1}: malformed array-of-table header: {line}");
                var path = line.Substring(2, line.Length - 4).Trim();
                currentTable = AppendArrayOfTable(root, path, lineNumber + 1);
                continue;
            }

            if (line[0] == '[')
            {
                if (!line.EndsWith("]"))
                    throw new FormatException($"line {lineNumber + 1}: malformed table header: {line}");
                var path = line.Substring(1, line.Length - 2).Trim();
                currentTable = ResolveTablePath(root, path, lineNumber + 1);
                continue;
            }

            ParseAssignment(currentTable, line, lineNumber + 1);
        }

        return root;
    }

    /// <summary>
    /// Parse a timeline TOML string and immediately construct the <see cref="TimelineAsset"/>.
    /// The <paramref name="sectionPath"/> identifies which sub-table to treat as the
    /// timeline root, defaulting to <c>"timeline"</c> for the node-TOML embedding.
    /// </summary>
    public static TimelineAsset LoadAsset(string toml, string sectionPath = "timeline")
    {
        var root = Parse(toml);
        if (!TryNavigate(root, sectionPath, out var section) || section is not Dictionary<string, object?> dict)
            throw new FormatException(
                $"timeline TOML: section '[{sectionPath}]' is missing or not a table");
        return TimelineTomlLoader.Load(dict);
    }

    // -----------------------------------------------------------------
    // Table / array-of-table navigation
    // -----------------------------------------------------------------

    private static Dictionary<string, object?> ResolveTablePath(
        Dictionary<string, object?> root, string dottedPath, int lineNumber)
    {
        Dictionary<string, object?> table = root;
        foreach (var segment in SplitPath(dottedPath, lineNumber))
        {
            table = StepInto(table, segment, lineNumber);
        }
        return table;
    }

    private static Dictionary<string, object?> AppendArrayOfTable(
        Dictionary<string, object?> root, string dottedPath, int lineNumber)
    {
        var segments = SplitPath(dottedPath, lineNumber);
        Dictionary<string, object?> parent = root;
        for (int i = 0; i < segments.Count - 1; i++)
        {
            parent = StepInto(parent, segments[i], lineNumber);
        }

        var last = segments[^1];
        if (!parent.TryGetValue(last, out var existing))
        {
            var list = new List<object?>();
            parent[last] = list;
            existing = list;
        }
        if (existing is not List<object?> arr)
            throw new FormatException(
                $"line {lineNumber}: '{dottedPath}' is not an array of tables");

        var fresh = new Dictionary<string, object?>();
        arr.Add(fresh);
        return fresh;
    }

    private static Dictionary<string, object?> StepInto(
        Dictionary<string, object?> parent, string segment, int lineNumber)
    {
        if (!parent.TryGetValue(segment, out var existing) || existing is null)
        {
            var fresh = new Dictionary<string, object?>();
            parent[segment] = fresh;
            return fresh;
        }
        if (existing is Dictionary<string, object?> dict) return dict;
        // For arrays-of-tables: when a header in the middle of a path refers to an array,
        // step into its current (last) element.
        if (existing is List<object?> list && list.Count > 0 && list[^1] is Dictionary<string, object?> tail)
            return tail;
        throw new FormatException(
            $"line {lineNumber}: '{segment}' already has a non-table value");
    }

    private static List<string> SplitPath(string dottedPath, int lineNumber)
    {
        if (string.IsNullOrEmpty(dottedPath))
            throw new FormatException($"line {lineNumber}: empty table path");
        var parts = dottedPath.Split('.', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        if (parts.Length == 0)
            throw new FormatException($"line {lineNumber}: empty table path");
        return new List<string>(parts);
    }

    private static bool TryNavigate(Dictionary<string, object?> root, string dottedPath, out object? value)
    {
        object? current = root;
        foreach (var segment in dottedPath.Split('.', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries))
        {
            if (current is Dictionary<string, object?> dict && dict.TryGetValue(segment, out var next))
                current = next;
            else
            {
                value = null;
                return false;
            }
        }
        value = current;
        return true;
    }

    // -----------------------------------------------------------------
    // Assignment + value parsing
    // -----------------------------------------------------------------

    private static void ParseAssignment(Dictionary<string, object?> table, string line, int lineNumber)
    {
        int eq = line.IndexOf('=');
        if (eq < 0)
            throw new FormatException($"line {lineNumber}: expected key = value, got: {line}");

        string key = line[..eq].Trim();
        string raw = line[(eq + 1)..].Trim();
        if (key.Length == 0)
            throw new FormatException($"line {lineNumber}: empty key in assignment");

        table[key] = ParseValue(raw, lineNumber);
    }

    private static object? ParseValue(string raw, int lineNumber)
    {
        if (raw.Length == 0)
            throw new FormatException($"line {lineNumber}: empty value");

        if (raw[0] == '"') return ParseString(raw, lineNumber);
        if (raw == "true") return true;
        if (raw == "false") return false;
        if (raw[0] == '[') return ParseArray(raw, lineNumber);

        return ParseNumber(raw, lineNumber);
    }

    private static string ParseString(string raw, int lineNumber)
    {
        if (raw.Length < 2 || raw[0] != '"' || raw[^1] != '"')
            throw new FormatException($"line {lineNumber}: malformed string literal: {raw}");

        var sb = new StringBuilder(raw.Length - 2);
        for (int i = 1; i < raw.Length - 1; i++)
        {
            char ch = raw[i];
            if (ch != '\\') { sb.Append(ch); continue; }
            if (i + 1 >= raw.Length - 1)
                throw new FormatException($"line {lineNumber}: dangling escape in string");
            char next = raw[++i];
            sb.Append(next switch
            {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                '\\' => '\\',
                '"' => '"',
                _ => throw new FormatException($"line {lineNumber}: unsupported escape '\\{next}'"),
            });
        }
        return sb.ToString();
    }

    private static object ParseNumber(string raw, int lineNumber)
    {
        // Float when a decimal point or scientific exponent is present.
        if (raw.Contains('.') || raw.IndexOfAny(['e', 'E']) >= 0)
        {
            if (double.TryParse(raw, NumberStyles.Float, CultureInfo.InvariantCulture, out double d))
                return d;
            throw new FormatException($"line {lineNumber}: malformed float: {raw}");
        }

        if (long.TryParse(raw, NumberStyles.Integer, CultureInfo.InvariantCulture, out long l))
            return l;

        throw new FormatException($"line {lineNumber}: malformed number: {raw}");
    }

    private static List<object?> ParseArray(string raw, int lineNumber)
    {
        if (raw.Length < 2 || raw[0] != '[' || raw[^1] != ']')
            throw new FormatException($"line {lineNumber}: malformed array literal: {raw}");

        var inner = raw[1..^1].Trim();
        var items = new List<object?>();
        if (inner.Length == 0) return items;

        int depth = 0;
        bool inString = false;
        int start = 0;
        for (int i = 0; i < inner.Length; i++)
        {
            char ch = inner[i];
            if (ch == '"' && (i == 0 || inner[i - 1] != '\\')) inString = !inString;
            else if (!inString && ch == '[') depth++;
            else if (!inString && ch == ']') depth--;
            else if (!inString && ch == ',' && depth == 0)
            {
                items.Add(ParseValue(inner[start..i].Trim(), lineNumber));
                start = i + 1;
            }
        }
        if (start < inner.Length)
            items.Add(ParseValue(inner[start..].Trim(), lineNumber));

        return items;
    }

    // -----------------------------------------------------------------
    // Comment stripping
    // -----------------------------------------------------------------

    /// <summary>
    /// Drop everything from the first unquoted '#' to end of line. Hashes inside double-quoted
    /// strings are preserved.
    /// </summary>
    private static string StripComment(string line)
    {
        bool inString = false;
        for (int i = 0; i < line.Length; i++)
        {
            char ch = line[i];
            if (ch == '"' && (i == 0 || line[i - 1] != '\\')) inString = !inString;
            else if (!inString && ch == '#') return line[..i];
        }
        return line;
    }
}
