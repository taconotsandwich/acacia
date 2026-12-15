using System.Globalization;
using System.Linq.Expressions;
using System.Reflection;
using System.Text.Json.Nodes;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Inspection;

/// <summary>A field path read off a selector: member names and constant indices.</summary>
internal sealed class FieldPath
{
    private readonly IReadOnlyList<(string? Name, int Index)> segments;

    private FieldPath(IReadOnlyList<(string? Name, int Index)> segments)
    {
        this.segments = segments;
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

    /// <summary>The node at this path; throws when the component has no such field.</summary>
    public JsonNode? Find(JsonObject values)
    {
        JsonNode? current = values;
        foreach (var segment in segments)
        {
            current = Child(current, segment);
        }

        return current;
    }

    public void Replace(JsonObject values, JsonNode? node)
    {
        JsonNode? parent = values;
        foreach (var segment in segments.Take(segments.Count - 1))
        {
            parent = Child(parent, segment);
        }

        var (name, index) = segments[^1];
        switch (parent)
        {
            case JsonObject container when name is not null && container.ContainsKey(name):
                container[name] = node;
                break;
            case JsonArray items when name is null && index < items.Count:
                items[index] = node;
                break;
            default:
                throw Missing();
        }
    }

    private JsonNode? Child(JsonNode? parent, (string? Name, int Index) segment) =>
        (parent, segment.Name) switch
        {
            (JsonObject container, string name) when container.TryGetPropertyValue(name, out var child) => child,
            (JsonArray items, null) when segment.Index < items.Count => items[segment.Index],
            _ => throw Missing(),
        };

    private ArgumentException Missing() => new($"The component has no serialized field '{Text}'.");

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
