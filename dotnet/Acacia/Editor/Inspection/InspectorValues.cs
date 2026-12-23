using System.Globalization;
using System.Numerics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Inspection;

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
            _ when U32MaskFields.IsMaskType(type) => U32MaskFields.FromBits(type, element.GetUInt32()),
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
            _ when U32MaskFields.IsMaskType(boxed.GetType()) => U32MaskFields
                .ToBits(boxed)
                .ToString(CultureInfo.InvariantCulture),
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
        type == typeof(sbyte)
        || type == typeof(byte)
        || type == typeof(short)
        || type == typeof(ushort)
        || type == typeof(int)
        || type == typeof(uint)
        || type == typeof(long)
        || type == typeof(ulong);

    // A name or an integer goes to the shared enum rule; anything else fails there.
    private static object EnumValue(JsonElement element) =>
        element.ValueKind switch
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
                $"'{path}' must be a finite number, found {number.ToString(CultureInfo.InvariantCulture)}."
            );

    private static double Finite(double number, string path) =>
        double.IsFinite(number)
            ? number
            : throw new FormatException(
                $"'{path}' must be a finite number, found {number.ToString(CultureInfo.InvariantCulture)}."
            );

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
        new(
            $"'{path}' is a {type.Name}; an inspector target reads and sets bool, integer, float, double, "
                + "string, enum, Vector2, Vector3, Vector4, Quaternion and Color fields."
        );
}
