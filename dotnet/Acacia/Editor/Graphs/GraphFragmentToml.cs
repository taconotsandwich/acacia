using System.Globalization;
using System.Text;
using System.Text.Json;

namespace Acacia.Editor.Graphs;

/// <summary>
/// TOML serializer and parser for <see cref="GraphFragment"/> clipboard payloads,
/// matching the <c>acacia-graph</c> TOML schema at format version 0.
/// </summary>
internal static class GraphFragmentToml
{
    internal static string Serialize(GraphFragment fragment)
    {
        var element = GraphJson.SerializeToElement(fragment);
        var sb = new StringBuilder();
        WriteTable(sb, element, Array.Empty<string>());
        return sb.ToString();
    }

    internal static GraphFragment Deserialize(string source)
    {
        ArgumentNullException.ThrowIfNull(source);
        var root = ParseDocument(source);
        var json = EmitJson(root);
        var fragment = GraphJson.Deserialize<GraphFragment>(json);
        if (fragment.FormatVersion != 0)
        {
            throw new FormatException($"Graph clipboard: unsupported version {fragment.FormatVersion}; expected 0.");
        }

        return fragment;
    }

    private static void WriteTable(StringBuilder sb, JsonElement obj, string[] path)
    {
        var nestedTables = new List<(string Key, JsonElement Value)>();
        var arrayTables = new List<(string Key, JsonElement Value)>();

        foreach (var prop in obj.EnumerateObject())
        {
            if (prop.Value.ValueKind == JsonValueKind.Null)
            {
                continue;
            }

            if (prop.Value.ValueKind == JsonValueKind.Object)
            {
                nestedTables.Add((prop.Name, prop.Value));
            }
            else if (
                prop.Value.ValueKind == JsonValueKind.Array
                && prop.Value.GetArrayLength() > 0
                && prop.Value[0].ValueKind == JsonValueKind.Object
            )
            {
                arrayTables.Add((prop.Name, prop.Value));
            }
            else
            {
                sb.Append(FormatKey(prop.Name)).Append(" = ");
                WriteInlineValue(sb, prop.Value);
                sb.AppendLine();
            }
        }

        foreach (var (key, value) in nestedTables)
        {
            var nextPath = path.Append(key).ToArray();
            if (sb.Length > 0)
            {
                sb.AppendLine();
            }

            sb.Append('[').Append(string.Join('.', nextPath.Select(FormatKey))).AppendLine("]");
            WriteTable(sb, value, nextPath);
        }

        foreach (var (key, array) in arrayTables)
        {
            var nextPath = path.Append(key).ToArray();
            var header = string.Join('.', nextPath.Select(FormatKey));
            foreach (var item in array.EnumerateArray())
            {
                if (sb.Length > 0)
                {
                    sb.AppendLine();
                }

                sb.Append("[[").Append(header).AppendLine("]]");
                WriteTable(sb, item, nextPath);
            }
        }
    }

    private static void WriteInlineValue(StringBuilder sb, JsonElement value)
    {
        switch (value.ValueKind)
        {
            case JsonValueKind.String:
                sb.Append(FormatString(value.GetString() ?? string.Empty));
                break;
            case JsonValueKind.True:
                sb.Append("true");
                break;
            case JsonValueKind.False:
                sb.Append("false");
                break;
            case JsonValueKind.Number:
                sb.Append(value.GetRawText());
                break;
            case JsonValueKind.Array:
                sb.Append('[');
                var first = true;
                foreach (var item in value.EnumerateArray())
                {
                    if (!first)
                    {
                        sb.Append(", ");
                    }

                    first = false;
                    WriteInlineValue(sb, item);
                }

                sb.Append(']');
                break;
            case JsonValueKind.Object:
                sb.Append("{ ");
                var firstProp = true;
                foreach (var prop in value.EnumerateObject())
                {
                    if (prop.Value.ValueKind == JsonValueKind.Null)
                    {
                        continue;
                    }

                    if (!firstProp)
                    {
                        sb.Append(", ");
                    }

                    firstProp = false;
                    sb.Append(FormatKey(prop.Name)).Append(" = ");
                    WriteInlineValue(sb, prop.Value);
                }

                sb.Append(" }");
                break;
            default:
                throw new FormatException($"Unsupported TOML value kind '{value.ValueKind}'.");
        }
    }

    private static string FormatKey(string key)
    {
        if (key.Length > 0 && key.All(ch => char.IsAsciiLetterOrDigit(ch) || ch == '_' || ch == '-'))
        {
            return key;
        }

        return FormatString(key);
    }

    private static string FormatString(string value)
    {
        var sb = new StringBuilder(value.Length + 2);
        sb.Append('"');
        foreach (var ch in value)
        {
            switch (ch)
            {
                case '\\':
                    sb.Append("\\\\");
                    break;
                case '"':
                    sb.Append("\\\"");
                    break;
                case '\n':
                    sb.Append("\\n");
                    break;
                case '\r':
                    sb.Append("\\r");
                    break;
                case '\t':
                    sb.Append("\\t");
                    break;
                default:
                    if (ch < 0x20)
                    {
                        sb.Append("\\u").Append(((int)ch).ToString("X4", CultureInfo.InvariantCulture));
                    }
                    else
                    {
                        sb.Append(ch);
                    }

                    break;
            }
        }

        sb.Append('"');
        return sb.ToString();
    }

    private static Dictionary<string, object?> ParseDocument(string source)
    {
        var root = new Dictionary<string, object?>(StringComparer.Ordinal);
        var current = root;
        var pos = 0;

        while (true)
        {
            SkipWhitespaceAndComments(source, ref pos);
            if (pos >= source.Length)
            {
                break;
            }

            if (source[pos] == '[')
            {
                var isArray = pos + 1 < source.Length && source[pos + 1] == '[';
                pos += isArray ? 2 : 1;
                var segments = ParseKeyPath(source, ref pos);
                SkipHorizontalWhitespace(source, ref pos);
                if (isArray)
                {
                    Expect(source, ref pos, ']');
                    Expect(source, ref pos, ']');
                    current = NavigateArrayTable(root, segments);
                }
                else
                {
                    Expect(source, ref pos, ']');
                    current = NavigateTable(root, segments);
                }

                SkipLineRest(source, ref pos);
                continue;
            }

            var keyPath = ParseKeyPath(source, ref pos);
            SkipHorizontalWhitespace(source, ref pos);
            Expect(source, ref pos, '=');
            SkipHorizontalWhitespace(source, ref pos);
            var value = ParseValue(source, ref pos);
            var target = NavigateTable(current, keyPath.Take(keyPath.Count - 1).ToList());
            target[keyPath[^1]] = value;
            SkipLineRest(source, ref pos);
        }

        return root;
    }

    private static Dictionary<string, object?> NavigateTable(Dictionary<string, object?> start, List<string> segments)
    {
        var current = start;
        foreach (var segment in segments)
        {
            if (!current.TryGetValue(segment, out var existing))
            {
                var next = new Dictionary<string, object?>(StringComparer.Ordinal);
                current[segment] = next;
                current = next;
            }
            else if (existing is Dictionary<string, object?> table)
            {
                current = table;
            }
            else if (existing is List<object?> list && list.Count > 0 && list[^1] is Dictionary<string, object?> last)
            {
                current = last;
            }
            else
            {
                throw new FormatException($"TOML key '{segment}' is not a table.");
            }
        }

        return current;
    }

    private static Dictionary<string, object?> NavigateArrayTable(
        Dictionary<string, object?> root,
        List<string> segments
    )
    {
        var parent = NavigateTable(root, segments.Take(segments.Count - 1).ToList());
        var leaf = segments[^1];
        if (!parent.TryGetValue(leaf, out var existing))
        {
            var list = new List<object?>();
            parent[leaf] = list;
            existing = list;
        }

        if (existing is not List<object?> array)
        {
            throw new FormatException($"TOML key '{leaf}' is not an array of tables.");
        }

        var entry = new Dictionary<string, object?>(StringComparer.Ordinal);
        array.Add(entry);
        return entry;
    }

    private static List<string> ParseKeyPath(string source, ref int pos)
    {
        var segments = new List<string>();
        while (true)
        {
            SkipHorizontalWhitespace(source, ref pos);
            segments.Add(ParseKeySegment(source, ref pos));
            SkipHorizontalWhitespace(source, ref pos);
            if (pos < source.Length && source[pos] == '.')
            {
                pos++;
                continue;
            }

            return segments;
        }
    }

    private static string ParseKeySegment(string source, ref int pos)
    {
        if (pos < source.Length && source[pos] == '"')
        {
            return ParseBasicString(source, ref pos);
        }

        if (pos < source.Length && source[pos] == '\'')
        {
            return ParseLiteralString(source, ref pos);
        }

        var start = pos;
        while (pos < source.Length && (char.IsAsciiLetterOrDigit(source[pos]) || source[pos] is '_' or '-'))
        {
            pos++;
        }

        if (pos == start)
        {
            throw new FormatException($"Expected TOML key at position {pos}.");
        }

        return source[start..pos];
    }

    private static object? ParseValue(string source, ref int pos)
    {
        if (pos >= source.Length)
        {
            throw new FormatException("Unexpected end of TOML input.");
        }

        return source[pos] switch
        {
            '"' => ParseBasicString(source, ref pos),
            '\'' => ParseLiteralString(source, ref pos),
            '[' => ParseArray(source, ref pos),
            '{' => ParseInlineTable(source, ref pos),
            _ => ParseBareScalar(source, ref pos),
        };
    }

    private static List<object?> ParseArray(string source, ref int pos)
    {
        Expect(source, ref pos, '[');
        var items = new List<object?>();
        while (true)
        {
            SkipWhitespaceAndComments(source, ref pos);
            if (pos < source.Length && source[pos] == ']')
            {
                pos++;
                return items;
            }

            items.Add(ParseValue(source, ref pos));
            SkipWhitespaceAndComments(source, ref pos);
            if (pos < source.Length && source[pos] == ',')
            {
                pos++;
            }
            else if (pos < source.Length && source[pos] == ']')
            {
                pos++;
                return items;
            }
            else
            {
                throw new FormatException($"Expected ',' or ']' in TOML array at position {pos}.");
            }
        }
    }

    private static Dictionary<string, object?> ParseInlineTable(string source, ref int pos)
    {
        Expect(source, ref pos, '{');
        var table = new Dictionary<string, object?>(StringComparer.Ordinal);
        while (true)
        {
            SkipHorizontalWhitespace(source, ref pos);
            if (pos < source.Length && source[pos] == '}')
            {
                pos++;
                return table;
            }

            var path = ParseKeyPath(source, ref pos);
            SkipHorizontalWhitespace(source, ref pos);
            Expect(source, ref pos, '=');
            SkipHorizontalWhitespace(source, ref pos);
            var val = ParseValue(source, ref pos);
            var target = NavigateTable(table, path.Take(path.Count - 1).ToList());
            target[path[^1]] = val;
            SkipHorizontalWhitespace(source, ref pos);
            if (pos < source.Length && source[pos] == ',')
            {
                pos++;
            }
            else if (pos < source.Length && source[pos] == '}')
            {
                pos++;
                return table;
            }
            else
            {
                throw new FormatException($"Expected ',' or '}}' in TOML inline table at position {pos}.");
            }
        }
    }

    private static string ParseBasicString(string source, ref int pos)
    {
        Expect(source, ref pos, '"');
        var sb = new StringBuilder();
        while (pos < source.Length)
        {
            var ch = source[pos++];
            if (ch == '"')
            {
                return sb.ToString();
            }

            if (ch == '\\')
            {
                if (pos >= source.Length)
                {
                    throw new FormatException("Unterminated escape in TOML string.");
                }

                var esc = source[pos++];
                switch (esc)
                {
                    case '"':
                        sb.Append('"');
                        break;
                    case '\\':
                        sb.Append('\\');
                        break;
                    case 'n':
                        sb.Append('\n');
                        break;
                    case 'r':
                        sb.Append('\r');
                        break;
                    case 't':
                        sb.Append('\t');
                        break;
                    case 'u':
                        sb.Append((char)Convert.ToInt32(source.Substring(pos, 4), 16));
                        pos += 4;
                        break;
                    default:
                        throw new FormatException($"Unsupported TOML escape '\\{esc}'.");
                }
            }
            else
            {
                sb.Append(ch);
            }
        }

        throw new FormatException("Unterminated TOML string.");
    }

    private static string ParseLiteralString(string source, ref int pos)
    {
        Expect(source, ref pos, '\'');
        var start = pos;
        while (pos < source.Length && source[pos] != '\'')
        {
            pos++;
        }

        if (pos >= source.Length)
        {
            throw new FormatException("Unterminated TOML literal string.");
        }

        var result = source[start..pos];
        pos++;
        return result;
    }

    private static object ParseBareScalar(string source, ref int pos)
    {
        var start = pos;
        while (pos < source.Length && source[pos] is not (' ' or '\t' or '\r' or '\n' or ',' or ']' or '}' or '#'))
        {
            pos++;
        }

        var raw = source[start..pos].Replace("_", string.Empty, StringComparison.Ordinal);
        if (string.Equals(raw, "true", StringComparison.Ordinal))
        {
            return true;
        }

        if (string.Equals(raw, "false", StringComparison.Ordinal))
        {
            return false;
        }

        if (!raw.Contains('.', StringComparison.Ordinal) && !raw.Contains('e', StringComparison.OrdinalIgnoreCase))
        {
            if (long.TryParse(raw, NumberStyles.Integer, CultureInfo.InvariantCulture, out var signed))
            {
                return signed;
            }

            if (ulong.TryParse(raw, NumberStyles.Integer, CultureInfo.InvariantCulture, out var unsigned))
            {
                return unsigned;
            }
        }

        if (double.TryParse(raw, NumberStyles.Float, CultureInfo.InvariantCulture, out var number))
        {
            return number;
        }

        throw new FormatException($"Invalid TOML scalar '{raw}'.");
    }

    private static void Expect(string source, ref int pos, char expected)
    {
        if (pos >= source.Length || source[pos] != expected)
        {
            throw new FormatException($"Expected '{expected}' at TOML position {pos}.");
        }

        pos++;
    }

    private static void SkipHorizontalWhitespace(string source, ref int pos)
    {
        while (pos < source.Length && source[pos] is ' ' or '\t')
        {
            pos++;
        }
    }

    private static void SkipWhitespaceAndComments(string source, ref int pos)
    {
        while (pos < source.Length)
        {
            if (source[pos] is ' ' or '\t' or '\r' or '\n')
            {
                pos++;
            }
            else if (source[pos] == '#')
            {
                while (pos < source.Length && source[pos] != '\n')
                {
                    pos++;
                }
            }
            else
            {
                break;
            }
        }
    }

    private static void SkipLineRest(string source, ref int pos)
    {
        SkipHorizontalWhitespace(source, ref pos);
        if (pos < source.Length && source[pos] == '#')
        {
            while (pos < source.Length && source[pos] != '\n')
            {
                pos++;
            }
        }

        if (pos < source.Length && source[pos] == '\r')
        {
            pos++;
        }

        if (pos < source.Length && source[pos] == '\n')
        {
            pos++;
        }
    }

    private static string EmitJson(Dictionary<string, object?> root)
    {
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            WriteNode(writer, root);
        }

        return Encoding.UTF8.GetString(stream.ToArray());
    }

    private static void WriteNode(Utf8JsonWriter writer, object? value)
    {
        switch (value)
        {
            case null:
                writer.WriteNullValue();
                break;
            case bool b:
                writer.WriteBooleanValue(b);
                break;
            case long l:
                writer.WriteNumberValue(l);
                break;
            case ulong u:
                writer.WriteNumberValue(u);
                break;
            case double d:
                writer.WriteNumberValue(d);
                break;
            case string s:
                writer.WriteStringValue(s);
                break;
            case List<object?> list:
                writer.WriteStartArray();
                foreach (var item in list)
                {
                    WriteNode(writer, item);
                }

                writer.WriteEndArray();
                break;
            case Dictionary<string, object?> dict:
                writer.WriteStartObject();
                foreach (var (key, item) in dict)
                {
                    writer.WritePropertyName(key);
                    WriteNode(writer, item);
                }

                writer.WriteEndObject();
                break;
            default:
                throw new FormatException($"Unsupported parsed TOML value '{value.GetType().Name}'.");
        }
    }
}
