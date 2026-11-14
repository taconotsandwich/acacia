using System.Globalization;
using System.Linq.Expressions;
using System.Numerics;
using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Inspection;

/// <summary>
/// The serialized fields of the component a <see cref="ComponentEditor{T}"/>
/// edits, named on <typeparamref name="T"/> (<c>Get(s =&gt; s.Range)</c>,
/// <c>Set(s =&gt; s.Points[0], value)</c>) so the script is never constructed.
/// It holds the values the command being edited leaves the component with.
/// Fields of type bool, an integer, float, double, string, an enum,
/// <see cref="Vector2"/>, <see cref="Vector3"/>, <see cref="Vector4"/>,
/// <see cref="Quaternion"/> or <see cref="Color"/> can be read and set.
/// </summary>
public sealed class InspectorTarget<T>
    where T : AcaciaScript
{
    private readonly JsonObject values;
    private readonly List<ComponentFieldEdit> edits = new();

    internal InspectorTarget(JsonObject values) => this.values = values;

    internal bool ReadOnly { get; set; }

    /// <summary>The path of <paramref name="field"/>, as a hook's <c>changed</c> names it.</summary>
    public PropertyPath Path<TValue>(Expression<Func<T, TValue>> field) =>
        new(FieldPath.Of(field).Text);

    public TValue Get<TValue>(Expression<Func<T, TValue>> field)
    {
        var path = FieldPath.Of(field);
        return InspectorValues.Read<TValue>(path.Find(values), path.Text);
    }

    /// <summary>
    /// Set <paramref name="field"/>; not allowed in <c>Validate</c>, except in
    /// its fix, nor in <c>GetFrameBounds</c>.
    /// </summary>
    public void Set<TValue>(Expression<Func<T, TValue>> field, TValue value)
    {
        if (ReadOnly)
        {
            throw new InvalidOperationException(
                "Validate and GetFrameBounds may not set fields; Validate may return " +
                "ValidationResult.Refuse with a fix that sets them.");
        }

        var path = FieldPath.Of(field);
        var (node, text) = InspectorValues.Write(value, path.Text);
        path.Replace(values, node);
        edits.RemoveAll(edit => edit.Path == path.Text);
        edits.Add(new ComponentFieldEdit(path.Text, text));
    }

    internal ComponentEditorReply Reply(ComponentEditorRefusal? refusal, ComponentFrameBounds? frameBounds = null) =>
        new(edits.ToArray(), refusal, frameBounds);
}

/// <summary>A field path read off a selector: member names and constant indices.</summary>
internal sealed class FieldPath
{
    private readonly IReadOnlyList<(string? Name, int Index)> segments;

    private FieldPath(IReadOnlyList<(string? Name, int Index)> segments)
    {
        this.segments = segments;
        Text = string.Concat(segments.Select((segment, position) => segment.Name switch
        {
            null => $"[{segment.Index.ToString(CultureInfo.InvariantCulture)}]",
            var name when position == 0 => name,
            var name => "." + name,
        }));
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

    private JsonNode? Child(JsonNode? parent, (string? Name, int Index) segment) => (parent, segment.Name) switch
    {
        (JsonObject container, string name) when container.TryGetPropertyValue(name, out var child) => child,
        (JsonArray items, null) when segment.Index < items.Count => items[segment.Index],
        _ => throw Missing(),
    };

    private ArgumentException Missing() =>
        new($"The component has no serialized field '{Text}'.");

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
        new($"'{field}' must name a field of the script: s => s.Range, s => s.Settings.Range or s => s.Points[0].",
            nameof(field));
}

/// <summary>Converts field values between the editor's JSON, the inspector's text form and C#.</summary>
internal static class InspectorValues
{
    public static TValue Read<TValue>(JsonNode? node, string path)
    {
        if (node is null)
        {
            return default!;
        }

        var element = JsonSerializer.SerializeToElement(node);
        var type = typeof(TValue);
        object value = type switch
        {
            _ when type == typeof(bool) => element.GetBoolean(),
            _ when type == typeof(string) => element.GetString()!,
            _ when type.IsEnum => DataValueReader.ToEnum(type, EnumValue(element), path),
            _ when type == typeof(ulong) => element.GetUInt64(),
            _ when IsInteger(type) => Convert.ChangeType(element.GetInt64(), type, CultureInfo.InvariantCulture),
            _ when type == typeof(float) => Finite((float)element.GetDouble(), path),
            _ when type == typeof(double) => Finite(element.GetDouble(), path),
            _ when type == typeof(Vector2) => new Vector2(Floats(element, 2, 2, path)),
            _ when type == typeof(Vector3) => new Vector3(Floats(element, 3, 3, path)),
            _ when type == typeof(Vector4) => new Vector4(Floats(element, 4, 4, path)),
            _ when type == typeof(Quaternion) => ToQuaternion(Floats(element, 4, 4, path), path),
            _ when type == typeof(Color) => ToColor(Floats(element, 3, 4, path)),
            _ => throw Unsupported(type, path),
        };
        return (TValue)value;
    }

    /// <summary>The JSON node and inspector text of <paramref name="value"/>.</summary>
    public static (JsonNode? Node, string Text) Write<TValue>(TValue value, string path)
    {
        object boxed = value ?? throw new ArgumentNullException(nameof(value), $"'{path}' cannot be set to null.");
        var text = boxed switch
        {
            bool flag => flag ? "true" : "false",
            string textValue => textValue,
            Enum variant => DataValueReader.EnumName(variant.GetType(), variant, path),
            float number => Number(number, path),
            double number => Number(number, path),
            Vector2 vector => Numbers(path, vector.X, vector.Y),
            Vector3 vector => Numbers(path, vector.X, vector.Y, vector.Z),
            Vector4 vector => Numbers(path, vector.X, vector.Y, vector.Z, vector.W),
            Quaternion rotation => Numbers(path, rotation.X, rotation.Y, rotation.Z, rotation.W),
            Color color => Numbers(path, color.R, color.G, color.B, color.A),
            _ when IsInteger(boxed.GetType()) => Convert.ToString(boxed, CultureInfo.InvariantCulture)!,
            _ => throw Unsupported(boxed.GetType(), path),
        };
        JsonNode? node = boxed switch
        {
            bool flag => JsonValue.Create(flag),
            string or Enum => JsonValue.Create(text),
            Vector2 or Vector3 or Vector4 or Quaternion or Color => JsonNode.Parse($"[{text}]"),
            _ => JsonNode.Parse(text),
        };
        return (node, text);
    }

    private static bool IsInteger(Type type) =>
        type == typeof(sbyte) || type == typeof(byte) || type == typeof(short) || type == typeof(ushort) ||
        type == typeof(int) || type == typeof(uint) || type == typeof(long) || type == typeof(ulong);

    // A name or an integer goes to the shared enum rule; anything else fails there.
    private static object EnumValue(JsonElement element) => element.ValueKind switch
    {
        JsonValueKind.String => element.GetString()!,
        JsonValueKind.Number when element.TryGetInt64(out long number) => number,
        _ => element,
    };

    private static float[] Floats(JsonElement element, int least, int most, string path)
    {
        var items = element.EnumerateArray().Select(item => Finite((float)item.GetDouble(), path)).ToArray();
        if (items.Length < least || items.Length > most)
        {
            throw new FormatException($"'{path}' expected {least} to {most} numbers, found {items.Length}.");
        }

        return items;
    }

    private static float Finite(float number, string path) =>
        float.IsFinite(number)
            ? number
            : throw new FormatException(
                $"'{path}' must be a finite number, found {number.ToString(CultureInfo.InvariantCulture)}.");

    private static double Finite(double number, string path) =>
        double.IsFinite(number)
            ? number
            : throw new FormatException(
                $"'{path}' must be a finite number, found {number.ToString(CultureInfo.InvariantCulture)}.");

    private static Quaternion ToQuaternion(float[] parts, string path) =>
        DataValueReader.NormalizeRotation(new Quaternion(parts[0], parts[1], parts[2], parts[3]), path);

    private static Color ToColor(float[] channels) =>
        new(channels[0], channels[1], channels[2], channels.Length == 4 ? channels[3] : 1f);

    private static string Number(double number, string path) =>
        double.IsFinite(number)
            ? number.ToString("R", CultureInfo.InvariantCulture)
            : throw new ArgumentOutOfRangeException(nameof(number), number, $"'{path}' must be a finite number.");

    private static string Number(float number, string path) =>
        float.IsFinite(number)
            ? number.ToString("R", CultureInfo.InvariantCulture)
            : throw new ArgumentOutOfRangeException(nameof(number), number, $"'{path}' must be a finite number.");

    private static string Numbers(string path, params float[] numbers) =>
        string.Join(",", numbers.Select(number => Number(number, path)));

    private static NotSupportedException Unsupported(Type type, string path) =>
        new($"'{path}' is a {type.Name}; an inspector target reads and sets bool, integer, float, double, " +
            "string, enum, Vector2, Vector3, Vector4, Quaternion and Color fields.");
}
