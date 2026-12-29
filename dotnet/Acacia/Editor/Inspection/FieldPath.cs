using System.Globalization;
using System.Linq.Expressions;
using System.Reflection;
using System.Text.Json.Nodes;

namespace Acacia.Editor.Inspection;

/// <summary>A field path read off a selector: member names and constant indices.</summary>
internal sealed class FieldPath
{
    private readonly IReadOnlyList<(string? Name, int Index)> _segments;

    private FieldPath(IReadOnlyList<(string? Name, int Index)> segments)
    {
        _segments = segments;
        Text = string.Concat(
            segments.Select(
                (segment, position) =>
                    segment.Name switch
                    {
                        null => $"[{segment.Index.ToString(CultureInfo.InvariantCulture)}]",
                        var name when position == 0 => name,
                        var name => "." + name,
                    }
            )
        );
    }

    public string Text { get; }

    public static FieldPath Of(LambdaExpression field)
    {
        var segments = new List<(string? Name, int Index)>();
        var current = field.Body;
        while (current != field.Parameters[0])
        {
            switch (current)
            {
                case MemberExpression { Member: FieldInfo or PropertyInfo, Expression: not null } member:
                    segments.Add((member.Member.Name, 0));
                    current = member.Expression;
                    break;
                case BinaryExpression { NodeType: ExpressionType.ArrayIndex } index:
                    segments.Add((null, Index(index.Right, field)));
                    current = index.Left;
                    break;
                case MethodCallExpression { Method.Name: "get_Item", Object: not null, Arguments.Count: 1 } call:
                    segments.Add((null, Index(call.Arguments[0], field)));
                    current = call.Object;
                    break;
                default:
                    throw Unsupported(field);
            }
        }

        if (segments.Count == 0 || segments[^1].Name is null)
        {
            throw Unsupported(field);
        }

        segments.Reverse();
        return new FieldPath(segments);
    }

    public static FieldPath Parse(string path)
    {
        if (string.IsNullOrWhiteSpace(path))
        {
            throw InvalidPath(path);
        }

        var segments = new List<(string? Name, int Index)>();
        int position = 0;
        while (position < path.Length)
        {
            if (path[position] == '[')
            {
                if (segments.Count == 0)
                {
                    throw InvalidPath(path);
                }

                int close = path.IndexOf(']', position + 1);
                if (close <= position + 1)
                {
                    throw InvalidPath(path);
                }

                string rawIndex = path.Substring(position + 1, close - position - 1);
                if (
                    !rawIndex.All(char.IsAsciiDigit)
                    || !int.TryParse(rawIndex, NumberStyles.None, CultureInfo.InvariantCulture, out int index)
                )
                {
                    throw InvalidPath(path);
                }

                segments.Add((null, index));
                position = close + 1;
                if (position < path.Length && path[position] == '.')
                {
                    position++;
                    if (position == path.Length || path[position] is '.' or '[' or ']')
                    {
                        throw InvalidPath(path);
                    }
                }
                else if (position < path.Length && path[position] != '[')
                {
                    throw InvalidPath(path);
                }
            }
            else
            {
                int start = position;
                while (position < path.Length && path[position] is not '.' and not '[' and not ']')
                {
                    position++;
                }

                if (position == start || (position < path.Length && path[position] == ']'))
                {
                    throw InvalidPath(path);
                }

                string segment = path.Substring(start, position - start);
                if (string.IsNullOrWhiteSpace(segment) || segment != segment.Trim())
                {
                    throw InvalidPath(path);
                }

                segments.Add((segment, 0));
                if (position < path.Length && path[position] == '.')
                {
                    position++;
                    if (position == path.Length || path[position] is '.' or '[' or ']')
                    {
                        throw InvalidPath(path);
                    }
                }
            }
        }

        return new FieldPath(segments);
    }

    public bool TryFind(JsonObject values, out JsonNode? node)
    {
        JsonNode? current = values;
        foreach (var segment in _segments)
        {
            if (!TryChild(current, segment, out current))
            {
                node = null;
                return false;
            }
        }

        node = current;
        return true;
    }

    /// <summary>The node at this path; throws when the component has no such field.</summary>
    public JsonNode? Find(JsonObject values) => TryFind(values, out var node) ? node : throw Missing();

    public void Replace(JsonObject values, JsonNode? node, bool allowInsert = false)
    {
        JsonNode? parent = values;
        foreach (var segment in _segments.Take(_segments.Count - 1))
        {
            if (!TryChild(parent, segment, out parent))
            {
                throw Missing();
            }
        }

        var (name, index) = _segments[^1];
        switch (parent)
        {
            case JsonObject container when name is not null && (allowInsert || container.ContainsKey(name)):
                container[name] = node;
                break;
            case JsonArray items when name is null && index < items.Count:
                items[index] = node;
                break;
            default:
                throw Missing();
        }
    }

    private static bool TryChild(JsonNode? parent, (string? Name, int Index) segment, out JsonNode? child)
    {
        switch (parent, segment.Name)
        {
            case (JsonObject container, string name) when container.TryGetPropertyValue(name, out child):
                return true;
            case (JsonArray items, null) when segment.Index < items.Count:
                child = items[segment.Index];
                return true;
            default:
                child = null;
                return false;
        }
    }

    private ArgumentException Missing() => new($"The component has no serialized field '{Text}'.");

    private static ArgumentException InvalidPath(string? path) => new($"Field path '{path}' is invalid.", nameof(path));

    private static int Index(Expression index, LambdaExpression field)
    {
        if (index.Type != typeof(int))
        {
            throw Unsupported(field);
        }

        try
        {
            var value = Expression.Lambda<Func<int>>(index).Compile(preferInterpretation: true)();
            return value >= 0 ? value : throw Unsupported(field);
        }
        catch (InvalidOperationException)
        {
            // The index reads the script itself, which a selector never constructs.
            throw Unsupported(field);
        }
    }

    private static ArgumentException Unsupported(LambdaExpression field) =>
        new(
            $"'{field}' must name a field of the script: s => s.Range, s => s.Settings.Range or s => s.Points[0].",
            nameof(field)
        );
}
