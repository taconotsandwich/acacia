using System.IO;
using System.Numerics;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace Acacia.Engine;

/// <summary>Property overrides applied when spawning a node asset.</summary>
public sealed class NodeOverrideSet
{
    private const uint BinaryMagic = 0x564F4E41;
    private const ushort BinaryVersion = 2;
    private const byte BinaryOperationSetProperty = 4;

    private readonly List<PropertySetOverride> _operations = new();

    /// <summary>Whether this override set has no operations.</summary>
    public bool IsEmpty => _operations.Count == 0;

    /// <summary>Set one typed authored field on a source node.</summary>
    public NodeOverrideSet Set<T>(NodeId sourceNode, NodeOverrideField<T> field, T value)
    {
        if (!field.IsValid)
            throw new ArgumentException("Node override field is not initialized.", nameof(field));
        return SetField(sourceNode, NodeOverrideFieldIdentity.From(field), field.Encode(value));
    }

    private NodeOverrideSet SetField(
        NodeId sourceNode,
        NodeOverrideFieldIdentity field,
        NodeOverrideValue value) =>
        SetField((NodeId?)sourceNode, field, value);

    private NodeOverrideSet SetField(
        NodeId? sourceNode,
        NodeOverrideFieldIdentity field,
        NodeOverrideValue value)
    {
        _operations.Add(new PropertySetOverride(sourceNode, field, value));
        return this;
    }

    internal byte[] ToBinaryBytes()
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, Encoding.UTF8);
        writer.Write(BinaryMagic);
        writer.Write(BinaryVersion);
        writer.Write((ushort)0);
        writer.Write(checked((uint)_operations.Count));
        foreach (var operation in _operations)
            WriteBinaryOperation(writer, operation);
        return stream.ToArray();
    }

    private static void WriteBinaryOperation(BinaryWriter writer, PropertySetOverride operation)
    {
        writer.Write(BinaryOperationSetProperty);
        writer.Write((byte)(operation.SourceNode.HasValue ? 1 : 0));
        if (operation.SourceNode.HasValue)
            WriteGuid(writer, operation.SourceNode.Value.Value);
        WriteGuid(writer, operation.Field.ComponentId);
        WriteGuid(writer, operation.Field.FieldId);
        operation.Value.WriteBinary(writer);
    }

    internal static void WriteBinaryString(BinaryWriter writer, string value)
    {
        byte[] bytes = Encoding.UTF8.GetBytes(value);
        writer.Write(checked((uint)bytes.Length));
        writer.Write(bytes);
    }

    private static unsafe void WriteGuid(BinaryWriter writer, Guid value)
    {
        Span<byte> bytes = stackalloc byte[16];
        fixed (byte* ptr = bytes)
            UuidConvert.ToBigEndian(value, ptr);
        writer.Write(bytes);
    }

    private sealed record PropertySetOverride(
        NodeId? SourceNode,
        NodeOverrideFieldIdentity Field,
        NodeOverrideValue Value);
}

/// <summary>Validation report for node asset overrides.</summary>
public sealed class NodeOverrideDiagnostics
{
    public static NodeOverrideDiagnostics Empty { get; } = new([]);

    public NodeOverrideDiagnostics(IReadOnlyList<NodeOverrideDiagnostic> items)
    {
        Items = items;
    }

    /// <summary>All diagnostics returned by validation.</summary>
    public IReadOnlyList<NodeOverrideDiagnostic> Items { get; }

    /// <summary>Whether validation returned no diagnostics.</summary>
    public bool IsEmpty => Items.Count == 0;

    /// <summary>Whether validation returned any error diagnostics.</summary>
    public bool HasErrors => Items.Any(item => item.Severity == NodeOverrideDiagnosticSeverity.Error);

    internal static NodeOverrideDiagnostics FromJson(string json)
    {
        if (string.IsNullOrWhiteSpace(json))
            return Empty;

        var document = JsonSerializer.Deserialize<NodeOverrideDiagnosticsJson>(
            json,
            NodeOverrideDiagnosticsJsonContext.Default.NodeOverrideDiagnosticsJson);
        if (document?.Items == null || document.Items.Length == 0)
            return Empty;

        var items = new NodeOverrideDiagnostic[document.Items.Length];
        for (int i = 0; i < document.Items.Length; i++)
        {
            var item = document.Items[i];
            items[i] = new NodeOverrideDiagnostic(
                ParseEnum(item.Severity, NodeOverrideDiagnosticSeverity.Unknown),
                ParseEnum(item.Kind, NodeOverrideDiagnosticKind.Unknown),
                item.Message ?? string.Empty,
                item.Key,
                Guid.TryParse(item.SourceNode, out Guid sourceNode)
                    ? new NodeId(sourceNode)
                    : null);
        }
        return new NodeOverrideDiagnostics(items);
    }

    public override string ToString()
    {
        if (Items.Count == 0)
            return "No node override diagnostics.";
        return string.Join(Environment.NewLine, Items.Select(item => item.ToString()));
    }

    private static TEnum ParseEnum<TEnum>(string? value, TEnum defaultValue)
        where TEnum : struct
    {
        return Enum.TryParse(value, ignoreCase: false, out TEnum parsed) ? parsed : defaultValue;
    }
}

/// <summary>One validation diagnostic for a node override operation.</summary>
public readonly record struct NodeOverrideDiagnostic(
    NodeOverrideDiagnosticSeverity Severity,
    NodeOverrideDiagnosticKind Kind,
    string Message,
    string? Key,
    NodeId? SourceNode)
{
    public override string ToString() => Key == null ? Message : $"{Key}: {Message}";
}

/// <summary>Severity of a node override diagnostic.</summary>
public enum NodeOverrideDiagnosticSeverity
{
    Unknown,
    Error,
    Warning,
}

/// <summary>Category of a node override diagnostic.</summary>
public enum NodeOverrideDiagnosticKind
{
    Unknown,
    InvalidSchema,
    InvalidPropertyPath,
    MissingTargetNode,
    UnknownComponent,
    MissingComponent,
    MissingProperty,
}

internal sealed class NodeOverrideDiagnosticsJson
{
    [JsonPropertyName("items")]
    public NodeOverrideDiagnosticJson[]? Items { get; set; }
}

internal sealed class NodeOverrideDiagnosticJson
{
    [JsonPropertyName("severity")]
    public string? Severity { get; set; }

    [JsonPropertyName("kind")]
    public string? Kind { get; set; }

    [JsonPropertyName("message")]
    public string? Message { get; set; }

    [JsonPropertyName("key")]
    public string? Key { get; set; }

    [JsonPropertyName("source_node")]
    public string? SourceNode { get; set; }
}

[JsonSerializable(typeof(NodeOverrideDiagnosticsJson))]
internal sealed partial class NodeOverrideDiagnosticsJsonContext : JsonSerializerContext
{
}

/// <summary>Component and property path addressed by a node override.</summary>
internal readonly record struct NodePropertyPath
{
    /// <summary>Create a component property path from a component name and dot-separated field path.</summary>
    public NodePropertyPath(string component, string propertyPath)
    {
        ValidateComponent(component);
        ValidatePropertyPath(propertyPath);
        Component = component;
        PropertyPath = propertyPath;
    }

    /// <summary>Component name targeted by this path.</summary>
    public string Component { get; }

    /// <summary>Dot-separated property path inside the component payload.</summary>
    public string PropertyPath { get; }

    public override string ToString() => $"{Component}/{PropertyPath}";

    internal static void ValidateComponent(string component)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(component);
        if (component.Contains('/') || component.Any(char.IsControl))
            throw new ArgumentException("Component names cannot contain '/' or control characters.", nameof(component));
    }

    internal static void ValidatePropertyPath(string propertyPath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(propertyPath);
        if (propertyPath.Contains('/') || propertyPath.Any(char.IsControl))
            throw new ArgumentException("Property paths cannot contain '/' or control characters.", nameof(propertyPath));
        if (propertyPath.Split('.').Any(string.IsNullOrEmpty))
            throw new ArgumentException("Property path segments cannot be empty.", nameof(propertyPath));
    }
}

/// <summary>Typed authored field that can be overridden when spawning a node asset.</summary>
public readonly record struct NodeOverrideField<T>
{
    internal NodeOverrideField(
        string component,
        string propertyPath,
        NodeOverrideFieldKind kind,
        Func<T, NodeOverrideValue>? encoder = null,
        string? componentKey = null)
    {
        NodePropertyPath.ValidateComponent(component);
        NodePropertyPath.ValidatePropertyPath(propertyPath);
        componentKey ??= NodeOverrideFieldIdentity.DefaultDescriptorKeyForComponent(component);
        Component = component;
        PropertyPath = propertyPath;
        ComponentKey = componentKey;
        ComponentId = NodeOverrideFieldIdentity.DescriptorIdForKey(componentKey);
        FieldId = NodeOverrideFieldIdentity.FieldIdFor(componentKey, propertyPath);
        Kind = kind;
        Encoder = encoder;
    }

    /// <summary>Native component name that owns this field.</summary>
    public string Component { get; }

    /// <summary>Authored field path inside the component payload.</summary>
    public string PropertyPath { get; }

    /// <summary>Stable descriptor key for the component that owns this field.</summary>
    public string ComponentKey { get; }

    /// <summary>Stable descriptor id for the component that owns this field.</summary>
    public Guid ComponentId { get; }

    /// <summary>Stable field id derived from the component descriptor key and field path.</summary>
    public Guid FieldId { get; }

    internal bool IsValid => !string.IsNullOrEmpty(Component) && !string.IsNullOrEmpty(PropertyPath);

    internal NodeOverrideFieldKind Kind { get; }

    private Func<T, NodeOverrideValue>? Encoder { get; }

    internal NodeOverrideValue Encode(T value)
    {
        if (Encoder != null)
            return Encoder(value);

        return Kind switch
        {
            NodeOverrideFieldKind.Boolean when value is bool typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.Int32 when value is int typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.Int64 when value is long typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.UInt32 when value is uint typed => NodeOverrideValue.From(checked((long)typed)),
            NodeOverrideFieldKind.UInt16 when value is ushort typed => NodeOverrideValue.From((long)typed),
            NodeOverrideFieldKind.Byte when value is byte typed => NodeOverrideValue.From((long)typed),
            NodeOverrideFieldKind.Float when value is float typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.Double when value is double typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.String when value is string typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.Vector2 when value is Vector2 typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.Vector3 when value is Vector3 typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.Vector4 when value is Vector4 typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.Quaternion when value is Quaternion typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.Color when value is Color typed => NodeOverrideValue.From(typed),
            NodeOverrideFieldKind.AssetRef when value is IAssetRef typed => NodeOverrideValue.From(typed.Id.Value.ToString()),
            NodeOverrideFieldKind.Material when value is Material typed => NodeOverrideValue.From(Material.LoHiToGuid(typed.IdLo, typed.IdHi).ToString()),
            _ => throw new ArgumentException($"Value type '{typeof(T).Name}' does not match node override field '{Component}/{PropertyPath}'."),
        };
    }
}

/// <summary>Factories for typed node override fields.</summary>
[System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
public static class NodeOverrideField
{
    public static NodeOverrideField<bool> Bool(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Boolean, componentKey: componentKey);

    public static NodeOverrideField<byte> Byte(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Byte, componentKey: componentKey);

    public static NodeOverrideField<ushort> UInt16(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.UInt16, componentKey: componentKey);

    public static NodeOverrideField<uint> UInt32(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.UInt32, componentKey: componentKey);

    public static NodeOverrideField<int> Int32(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Int32, componentKey: componentKey);

    public static NodeOverrideField<long> Int64(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Int64, componentKey: componentKey);

    public static NodeOverrideField<float> Float(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Float, componentKey: componentKey);

    public static NodeOverrideField<double> Double(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Double, componentKey: componentKey);

    public static NodeOverrideField<string> String(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.String, componentKey: componentKey);

    public static NodeOverrideField<Vector2> Vector2(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Vector2, componentKey: componentKey);

    public static NodeOverrideField<Vector3> Vector3(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Vector3, componentKey: componentKey);

    public static NodeOverrideField<Vector4> Vector4(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Vector4, componentKey: componentKey);

    public static NodeOverrideField<Quaternion> Quaternion(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Quaternion, componentKey: componentKey);

    public static NodeOverrideField<Color> Color(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Color, componentKey: componentKey);

    public static NodeOverrideField<AssetRef<TAsset>> AssetRef<TAsset>(
        string component,
        string propertyPath,
        string? componentKey = null)
        where TAsset : Asset =>
        new(component, propertyPath, NodeOverrideFieldKind.AssetRef, componentKey: componentKey);

    public static NodeOverrideField<Material> Material(string component, string propertyPath, string? componentKey = null) =>
        new(component, propertyPath, NodeOverrideFieldKind.Material, componentKey: componentKey);

    public static NodeOverrideField<TEnum> Enum<TEnum>(
        string component,
        string propertyPath,
        string? componentKey = null)
        where TEnum : struct, Enum =>
        new(
            component,
            propertyPath,
            NodeOverrideFieldKind.String,
            value => NodeOverrideValue.From(value.ToString()),
            componentKey);
}

internal enum NodeOverrideFieldKind
{
    Boolean,
    Byte,
    UInt16,
    UInt32,
    Int32,
    Int64,
    Float,
    Double,
    String,
    Vector2,
    Vector3,
    Vector4,
    Quaternion,
    Color,
    AssetRef,
    Material,
}

internal readonly record struct NodeOverrideFieldIdentity(
    string Component,
    string PropertyPath,
    string ComponentKey,
    Guid ComponentId,
    Guid FieldId)
{
    private static readonly byte[] UrlNamespace =
    [
        0x6b, 0xa7, 0xb8, 0x11, 0x9d, 0xad, 0x11, 0xd1,
        0x80, 0xb4, 0x00, 0xc0, 0x4f, 0xd4, 0x30, 0xc8,
    ];

    public static NodeOverrideFieldIdentity From<T>(NodeOverrideField<T> field) =>
        new(field.Component, field.PropertyPath, field.ComponentKey, field.ComponentId, field.FieldId);

    public static string DefaultDescriptorKeyForComponent(string component) =>
        component switch
        {
            "LocalTransform3D" or "Transform3D" => "acacia.core.Transform3D",
            "LocalTransform2D" or "Transform2D" => "acacia.core.Transform2D",
            "GlobalTransform3D" => "acacia.core.GlobalTransform3D",
            "Layers" => "acacia.core.Layers",
            "Parent" => "acacia.core.Parent",
            "Children" => "acacia.core.Children",
            "Name" => "acacia.core.Name",
            "GameTag" => "acacia.core.GameTag",
            "Disabled" => "acacia.core.Disabled",
            "DisabledByParent" => "acacia.core.DisabledByParent",
            "Camera3D" => "acacia.render.Camera3D",
            "MeshFilter3D" => "acacia.render.MeshFilter3D",
            "MeshRenderer3D" => "acacia.render.MeshRenderer3D",
            "BillboardRenderer3D" => "acacia.render.BillboardRenderer3D",
            "ParticleSystem3D" => "acacia.render.ParticleSystem3D",
            "DirectionalLight3D" => "acacia.render.DirectionalLight3D",
            "PointLight3D" => "acacia.render.PointLight3D",
            "SpotLight3D" => "acacia.render.SpotLight3D",
            "LineRenderer3D" => "acacia.line.LineRenderer3D",
            "TrailRenderer3D" => "acacia.line.TrailRenderer3D",
            "Animator3D" => "acacia.animation.Animator3D",
            "SpriteRenderer2D" => "acacia.sprite.SpriteRenderer2D",
            "Animator2D" => "acacia.sprite.Animator2D",
            "Cloth3D" => "acacia.cloth.Cloth3D",
            "Collider3D" => "acacia.physics.Collider3D",
            "ColliderProps" => "acacia.physics.ColliderProps",
            "Rigidbody3D" => "acacia.physics.Rigidbody3D",
            "CharacterController3D" => "acacia.physics.CharacterController3D",
            "AudioSource3D" => "acacia.audio.AudioSource3D",
            "AudioListener3D" => "acacia.audio.AudioListener3D",
            "AudioSource2D" => "acacia.audio.AudioSource2D",
            "AudioListener2D" => "acacia.audio.AudioListener2D",
            "UICanvas" => "acacia.ui.Canvas",
            _ when component.Contains("://", StringComparison.Ordinal)
                || component.StartsWith("acacia.", StringComparison.Ordinal) => component,
            _ => "acacia.component." + component,
        };

    public static Guid DescriptorIdForKey(string key) =>
        UuidV5("acacia://descriptor/" + key);

    public static Guid FieldIdFor(string componentKey, string fieldPath) =>
        UuidV5("acacia://descriptor/" + componentKey + "#field/" + fieldPath);

    private static Guid UuidV5(string name)
    {
        byte[] nameBytes = Encoding.UTF8.GetBytes(name);
        byte[] input = new byte[UrlNamespace.Length + nameBytes.Length];
        Buffer.BlockCopy(UrlNamespace, 0, input, 0, UrlNamespace.Length);
        Buffer.BlockCopy(nameBytes, 0, input, UrlNamespace.Length, nameBytes.Length);

        byte[] hash = SHA1.HashData(input);
        hash[6] = (byte)((hash[6] & 0x0F) | 0x50);
        hash[8] = (byte)((hash[8] & 0x3F) | 0x80);

        return Guid.Parse(
            string.Create(36, hash, static (chars, bytes) =>
            {
                int offset = 0;
                for (int i = 0; i < 16; i++)
                {
                    if (i == 4 || i == 6 || i == 8 || i == 10)
                        chars[offset++] = '-';
                    byte value = bytes[i];
                    chars[offset++] = ToHex(value >> 4);
                    chars[offset++] = ToHex(value & 0x0F);
                }
            }));

        static char ToHex(int value) => (char)(value < 10 ? '0' + value : 'a' + value - 10);
    }
}

/// <summary>Primitive value supported by a node override.</summary>
internal readonly record struct NodeOverrideValue
{
    private const byte BinaryValueBoolean = 1;
    private const byte BinaryValueInteger = 2;
    private const byte BinaryValueFloat = 3;
    private const byte BinaryValueString = 4;
    private const byte BinaryValueFloatArray = 5;

    private enum ValueKind
    {
        Boolean,
        Integer,
        Float,
        String,
        FloatArray,
    }

    private readonly ValueKind _kind;
    private readonly bool _boolValue;
    private readonly long _integerValue;
    private readonly double _floatValue;
    private readonly string? _stringValue;
    private readonly double[]? _floatArrayValue;

    private NodeOverrideValue(ValueKind kind, bool boolValue, long integerValue, double floatValue, string? stringValue, double[]? floatArrayValue)
    {
        _kind = kind;
        _boolValue = boolValue;
        _integerValue = integerValue;
        _floatValue = floatValue;
        _stringValue = stringValue;
        _floatArrayValue = floatArrayValue;
    }

    /// <summary>Create a boolean override value.</summary>
    public static NodeOverrideValue From(bool value) => new(ValueKind.Boolean, value, 0, 0, null, null);

    /// <summary>Create an integer override value.</summary>
    public static NodeOverrideValue From(int value) => From((long)value);

    /// <summary>Create an integer override value.</summary>
    public static NodeOverrideValue From(long value) => new(ValueKind.Integer, false, value, 0, null, null);

    /// <summary>Create a floating-point override value.</summary>
    public static NodeOverrideValue From(float value) => From((double)value);

    /// <summary>Create a floating-point override value.</summary>
    public static NodeOverrideValue From(double value)
    {
        if (!double.IsFinite(value))
            throw new ArgumentOutOfRangeException(nameof(value), "Node override float values must be finite.");
        return new NodeOverrideValue(ValueKind.Float, false, 0, value, null, null);
    }

    /// <summary>Create a string override value.</summary>
    public static NodeOverrideValue From(string value)
    {
        ArgumentNullException.ThrowIfNull(value);
        return new NodeOverrideValue(ValueKind.String, false, 0, 0, value, null);
    }

    /// <summary>Create a two-float array override value.</summary>
    public static NodeOverrideValue From(Vector2 value) => FromArray(value.X, value.Y);

    /// <summary>Create a three-float array override value.</summary>
    public static NodeOverrideValue From(Vector3 value) => FromArray(value.X, value.Y, value.Z);

    /// <summary>Create a four-float array override value.</summary>
    public static NodeOverrideValue From(Vector4 value) => FromArray(value.X, value.Y, value.Z, value.W);

    /// <summary>Create a quaternion override value as x, y, z, w.</summary>
    public static NodeOverrideValue From(Quaternion value) => FromArray(value.X, value.Y, value.Z, value.W);

    /// <summary>Create a color override value as r, g, b, a.</summary>
    public static NodeOverrideValue From(Color value) => FromArray(value.R, value.G, value.B, value.A);

    public static implicit operator NodeOverrideValue(bool value) => From(value);
    public static implicit operator NodeOverrideValue(int value) => From(value);
    public static implicit operator NodeOverrideValue(long value) => From(value);
    public static implicit operator NodeOverrideValue(float value) => From(value);
    public static implicit operator NodeOverrideValue(double value) => From(value);
    public static implicit operator NodeOverrideValue(string value) => From(value);
    public static implicit operator NodeOverrideValue(Vector2 value) => From(value);
    public static implicit operator NodeOverrideValue(Vector3 value) => From(value);
    public static implicit operator NodeOverrideValue(Vector4 value) => From(value);
    public static implicit operator NodeOverrideValue(Quaternion value) => From(value);
    public static implicit operator NodeOverrideValue(Color value) => From(value);

    internal void WriteBinary(BinaryWriter writer)
    {
        switch (_kind)
        {
            case ValueKind.Boolean:
                writer.Write(BinaryValueBoolean);
                writer.Write((byte)(_boolValue ? 1 : 0));
                break;
            case ValueKind.Integer:
                writer.Write(BinaryValueInteger);
                writer.Write(_integerValue);
                break;
            case ValueKind.Float:
                writer.Write(BinaryValueFloat);
                writer.Write(_floatValue);
                break;
            case ValueKind.String:
                writer.Write(BinaryValueString);
                NodeOverrideSet.WriteBinaryString(writer, _stringValue ?? string.Empty);
                break;
            case ValueKind.FloatArray:
                writer.Write(BinaryValueFloatArray);
                var values = _floatArrayValue ?? [];
                writer.Write(checked((uint)values.Length));
                for (int i = 0; i < values.Length; i++)
                    writer.Write(values[i]);
                break;
        }
    }

    private static NodeOverrideValue FromArray(params double[] values)
    {
        foreach (double value in values)
        {
            if (!double.IsFinite(value))
                throw new ArgumentOutOfRangeException(nameof(values), "Node override float array values must be finite.");
        }
        return new NodeOverrideValue(ValueKind.FloatArray, false, 0, 0, null, values.ToArray());
    }
}
