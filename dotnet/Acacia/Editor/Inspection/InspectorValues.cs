using System.Collections;
using System.Globalization;
using System.Numerics;
using System.Reflection;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Serialization;

namespace Acacia.Editor.Inspection;

/// <summary>Converts field values between the editor's JSON, the inspector's text form and C#.</summary>
internal static class InspectorValues
{
    private static readonly HashSet<string> FrameworkPublicKeyTokens = new(StringComparer.OrdinalIgnoreCase)
    {
        "b77a5c561934e089",
        "b03f5f7f11d50a3a",
        "7cec85d7bea7798e",
        "cc7b13ffcd2ddd51",
        "31bf3856ad364e35",
        "adb9793829ddae60",
    };

    public static TValue Read<TValue>(JsonNode? node, string path, Assembly? consumer = null) =>
        (TValue)ReadBoxed(node, typeof(TValue), path, consumer ?? typeof(TValue).Assembly)!;

    /// <summary>The JSON node and inspector text of <paramref name="value"/>.</summary>
    public static (JsonNode? Node, string Text) Write<TValue>(TValue value, string path, Assembly? consumer = null)
    {
        var (node, text, _) = WriteValue(value, path, consumer);
        return (node, text);
    }

    public static (JsonNode? Node, string Text, bool Structured) WriteValue<TValue>(
        TValue value,
        string path,
        Assembly? consumer = null
    )
    {
        object boxed = value ?? throw new ArgumentNullException(nameof(value), $"'{path}' cannot be set to null.");
        var type = boxed.GetType();
        return WriteValueBoxed(boxed, type, path, consumer ?? type.Assembly);
    }

    private static (JsonNode? Node, string Text, bool Structured) WriteValueBoxed(
        object boxed,
        Type type,
        string path,
        Assembly consumer
    )
    {
        if (TryWriteCollection(boxed, type, path, consumer, out var collectionNode))
        {
            return (collectionNode, string.Empty, true);
        }

        if (TryWriteRef(boxed, type, out string? refText))
        {
            return (JsonValue.Create(refText), refText, false);
        }

        if (IsSerializableTableType(type))
        {
            return (WriteTable(boxed, type, path, consumer), string.Empty, true);
        }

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
            _ when IsInteger(type) => Convert.ToString(boxed, CultureInfo.InvariantCulture)!,
            _ when U32MaskFields.IsMaskType(type) => U32MaskFields.ToBits(boxed).ToString(CultureInfo.InvariantCulture),
            _ => throw Unsupported(type, path),
        };
        JsonNode? node = boxed switch
        {
            bool flag => JsonValue.Create(flag),
            string or Enum => JsonValue.Create(text),
            Vector2 or Vector3 or Vector4 or Quaternion or Color => JsonNode.Parse($"[{text}]"),
            _ => JsonNode.Parse(text),
        };
        return (node, text, false);
    }

    private static object? ReadBoxed(JsonNode? node, Type type, string path, Assembly consumer)
    {
        if (node is null)
        {
            return type.IsValueType ? CreateInstance(type, path) : null;
        }

        var element = JsonSerializer.SerializeToElement(node);
        if (type == typeof(AssetId))
        {
            string raw = element.GetString() ?? string.Empty;
            return raw.Length == 0 ? AssetId.Empty : AssetId.Parse(raw);
        }

        if (IsAssetRef(type))
        {
            return ReadAssetRef(type, element);
        }

        if (type == typeof(NodeRef))
        {
            string raw = element.GetString() ?? string.Empty;
            return raw.Length == 0 ? default : new NodeRef(raw);
        }

        if (type.IsArray && type.GetArrayRank() == 1)
        {
            return ReadArray(node, type.GetElementType()!, path, consumer);
        }

        if (IsList(type))
        {
            return ReadList(node, type, type.GetGenericArguments()[0], path, consumer);
        }

        if (TryReadScalar(element, type, path, out object scalar))
        {
            return scalar;
        }

        if (IsSerializableTableType(type))
        {
            if (node is not JsonObject obj)
            {
                throw new FormatException($"'{path}' expected a JSON object for {type.Name}.");
            }

            return ReadTable(obj, type, path, consumer);
        }

        throw Unsupported(type, path);
    }

    private static bool TryReadScalar(JsonElement element, Type type, string path, out object value)
    {
        if (type == typeof(bool))
        {
            value = element.GetBoolean();
            return true;
        }

        if (type == typeof(string))
        {
            value = element.GetString()!;
            return true;
        }

        if (type.IsEnum)
        {
            value = DataValueReader.ToEnum(type, EnumValue(element), path);
            return true;
        }

        if (U32MaskFields.IsMaskType(type))
        {
            value = U32MaskFields.FromBits(type, element.GetUInt32());
            return true;
        }

        if (type == typeof(ulong))
        {
            value = element.GetUInt64();
            return true;
        }

        if (IsInteger(type))
        {
            value = Convert.ChangeType(element.GetInt64(), type, CultureInfo.InvariantCulture);
            return true;
        }

        if (type == typeof(float))
        {
            value = Finite((float)element.GetDouble(), path);
            return true;
        }

        if (type == typeof(double))
        {
            value = Finite(element.GetDouble(), path);
            return true;
        }

        if (type == typeof(Vector2))
        {
            value = new Vector2(Floats(element, 2, 2, path));
            return true;
        }

        if (type == typeof(Vector3))
        {
            value = new Vector3(Floats(element, 3, 3, path));
            return true;
        }

        if (type == typeof(Vector4))
        {
            value = new Vector4(Floats(element, 4, 4, path));
            return true;
        }

        if (type == typeof(Quaternion))
        {
            value = ToQuaternion(Floats(element, 4, 4, path), path);
            return true;
        }

        if (type == typeof(Color))
        {
            value = ToColor(Floats(element, 3, 4, path));
            return true;
        }

        value = null!;
        return false;
    }

    private static Array ReadArray(JsonNode node, Type elementType, string path, Assembly consumer)
    {
        if (node is not JsonArray items)
        {
            throw new FormatException($"'{path}' expected a JSON array.");
        }

        var array = Array.CreateInstance(elementType, items.Count);
        for (int index = 0; index < items.Count; index++)
        {
            array.SetValue(ReadBoxed(items[index], elementType, $"{path}[{index}]", consumer), index);
        }

        return array;
    }

    private static IList ReadList(JsonNode node, Type listType, Type elementType, string path, Assembly consumer)
    {
        if (node is not JsonArray items)
        {
            throw new FormatException($"'{path}' expected a JSON array.");
        }

        var list = (IList)Activator.CreateInstance(listType)!;
        for (int index = 0; index < items.Count; index++)
        {
            list.Add(ReadBoxed(items[index], elementType, $"{path}[{index}]", consumer));
        }

        return list;
    }

    private static bool TryWriteCollection(object boxed, Type type, string path, Assembly consumer, out JsonNode node)
    {
        if ((type.IsArray && type.GetArrayRank() == 1) || IsList(type))
        {
            var array = new JsonArray();
            int index = 0;
            foreach (object? item in (IEnumerable)boxed)
            {
                if (item is null)
                {
                    array.Add((JsonNode?)null);
                }
                else
                {
                    var (itemNode, _, _) = WriteValueBoxed(item, item.GetType(), $"{path}[{index}]", consumer);
                    array.Add(itemNode);
                }

                index++;
            }

            node = array;
            return true;
        }

        node = null!;
        return false;
    }

    private static bool TryWriteRef(object boxed, Type type, out string text)
    {
        if (boxed is AssetId assetId)
        {
            text = assetId == AssetId.Empty ? string.Empty : assetId.ToString();
            return true;
        }

        if (IsAssetRef(type))
        {
            var id = (AssetId)type.GetProperty("Id")!.GetValue(boxed)!;
            text = id == AssetId.Empty ? string.Empty : id.ToString();
            return true;
        }

        if (boxed is NodeRef nodeRef)
        {
            text = nodeRef.Value ?? string.Empty;
            return true;
        }

        text = string.Empty;
        return false;
    }

    private static object ReadAssetRef(Type type, JsonElement element)
    {
        object raw = element.ValueKind == JsonValueKind.String ? element.GetString()! : element;
        try
        {
            return typeof(DataValueReader)
                .GetMethod(nameof(DataValueReader.ToAssetRef))!
                .MakeGenericMethod(type.GetGenericArguments()[0])
                .Invoke(null, [raw])!;
        }
        catch (TargetInvocationException error) when (error.InnerException is not null)
        {
            System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(error.InnerException).Throw();
            throw;
        }
    }

    private static bool IsSerializableTableType(Type type)
    {
        if (
            type.IsPrimitive
            || type.IsEnum
            || type.IsInterface
            || type.IsAbstract
            || type.IsArray
            || type == typeof(string)
            || type == typeof(Vector2)
            || type == typeof(Vector3)
            || type == typeof(Vector4)
            || type == typeof(Quaternion)
            || type == typeof(Color)
            || type == typeof(AssetId)
            || type == typeof(NodeRef)
            || IsAssetRef(type)
            || IsList(type)
            || U32MaskFields.IsMaskType(type)
            || typeof(Node).IsAssignableFrom(type)
            || typeof(Component).IsAssignableFrom(type)
            || typeof(Asset).IsAssignableFrom(type)
        )
        {
            return false;
        }

        return type.IsDefined(typeof(SerializableAttribute), inherit: false) && !IsFrameworkAssembly(type.Assembly);
    }

    private static bool IsFrameworkAssembly(Assembly assembly)
    {
        byte[]? token = assembly.GetName().GetPublicKeyToken();
        if (token is null || token.Length == 0)
        {
            return false;
        }

        return FrameworkPublicKeyTokens.Contains(Convert.ToHexString(token));
    }

    /// <summary>
    /// Collects the serialized instance fields of <paramref name="type"/> by the generator's rule:
    /// public or same-assembly <c>[SerializeField]</c>, excluding <c>static</c>, <c>const</c>,
    /// <c>readonly</c> and <c>[NonSerialized]</c>, most-derived field winning per name.
    /// </summary>
    private static List<FieldInfo> SerializedFields(Type type, Assembly consumer)
    {
        var fields = new List<FieldInfo>();
        var names = new HashSet<string>(StringComparer.Ordinal);
        for (
            Type? current = type;
            current is not null && current != typeof(object) && current != typeof(ValueType);
            current = current.BaseType
        )
        {
            foreach (
                FieldInfo field in current.GetFields(
                    BindingFlags.DeclaredOnly | BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic
                )
            )
            {
                if (IsSerializedField(field, consumer) && names.Add(field.Name))
                {
                    fields.Add(field);
                }
            }
        }

        return fields;
    }

    private static bool IsSerializedField(FieldInfo field, Assembly consumer)
    {
        if (
            field.IsStatic
            || field.IsLiteral
            || field.IsInitOnly
            || field.IsDefined(typeof(NonSerializedAttribute), inherit: false)
        )
        {
            return false;
        }

        if (field.IsPublic)
        {
            return true;
        }

        return field.DeclaringType?.Assembly == consumer
            && field.IsDefined(typeof(SerializeFieldAttribute), inherit: false);
    }

    private static object ReadTable(JsonObject obj, Type type, string path, Assembly consumer)
    {
        object instance = CreateInstance(type, path);
        List<FieldInfo> fields = SerializedFields(type, consumer);
        var claimed = new HashSet<string>(fields.Select(field => field.Name), StringComparer.Ordinal);
        foreach (FieldInfo field in fields)
        {
            List<string>? formerNames = ClaimFormerNames(field, claimed);
            if (!TryGetTableMember(obj, field.Name, formerNames, out JsonNode? memberNode))
            {
                continue;
            }

            object? memberValue = ReadBoxed(memberNode, field.FieldType, $"{path}.{field.Name}", consumer);
            field.SetValue(instance, memberValue);
        }

        return instance;
    }

    private static JsonObject WriteTable(object boxed, Type type, string path, Assembly consumer)
    {
        var obj = new JsonObject();
        foreach (FieldInfo field in SerializedFields(type, consumer))
        {
            object? memberValue = field.GetValue(boxed);
            if (memberValue is null)
            {
                if (field.FieldType == typeof(string))
                {
                    obj[field.Name] = JsonValue.Create(string.Empty);
                }

                continue;
            }

            var (memberNode, _, _) = WriteValueBoxed(
                memberValue,
                memberValue.GetType(),
                $"{path}.{field.Name}",
                consumer
            );
            obj[field.Name] = memberNode;
        }

        return obj;
    }

    private static List<string>? ClaimFormerNames(FieldInfo field, HashSet<string> claimed)
    {
        var attribute = field.GetCustomAttribute<FormerlyNamedAttribute>(inherit: false);
        if (attribute is null || attribute.Names.Count == 0)
        {
            return null;
        }

        List<string>? kept = null;
        foreach (string former in attribute.Names)
        {
            if (string.IsNullOrEmpty(former) || former == field.Name || !claimed.Add(former))
            {
                continue;
            }

            kept ??= new List<string>();
            kept.Add(former);
        }

        return kept;
    }

    private static bool TryGetTableMember(JsonObject obj, string name, List<string>? formerNames, out JsonNode? value)
    {
        if (obj.TryGetPropertyValue(name, out value))
        {
            return true;
        }

        if (formerNames is not null)
        {
            foreach (string former in formerNames)
            {
                if (obj.TryGetPropertyValue(former, out value))
                {
                    return true;
                }
            }
        }

        value = null;
        return false;
    }

    private static object CreateInstance(Type type, string path)
    {
        try
        {
            return Activator.CreateInstance(type, nonPublic: true)
                ?? throw new FormatException($"'{path}' could not construct {type.Name}.");
        }
        catch (MissingMethodException error)
        {
            throw new FormatException(
                $"'{path}' cannot construct {type.Name} without a parameterless constructor.",
                error
            );
        }
    }

    private static bool IsAssetRef(Type type) =>
        type.IsGenericType && type.GetGenericTypeDefinition() == typeof(AssetRef<>);

    private static bool IsList(Type type) => type.IsGenericType && type.GetGenericTypeDefinition() == typeof(List<>);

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
                + "string, enum, Vector2, Vector3, Vector4, Quaternion, Color, AssetRef, AssetId, NodeRef, "
                + "arrays, List<T> and [Serializable] types."
        );
}
