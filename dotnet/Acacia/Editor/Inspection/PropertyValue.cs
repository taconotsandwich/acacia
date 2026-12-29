using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>Typed editor property value backed by canonical value shapes (no raw object payloads).</summary>
public readonly record struct PropertyValue
{
    public PropertyValueKind Kind { get; init; }
    public ValueShape? Shape { get; init; }
    public bool BoolValue { get; init; }
    public long IntValue { get; init; }
    public ulong UIntValue { get; init; }
    public double FloatValue { get; init; }
    public string? StringValue { get; init; }
    public Vector2 Vector2Value { get; init; }
    public Vector3 Vector3Value { get; init; }
    public Vector4 Vector4Value { get; init; }
    public Quaternion QuaternionValue { get; init; }
    public Color ColorValue { get; init; }
    public NodeRef NodeValue { get; init; }
    public AssetId AssetValue { get; init; }
    public ulong IdValue { get; init; }
    public ulong ReferenceId { get; init; }
    public ulong? ConcreteTypeId { get; init; }
    public string? TypeName { get; init; }
    public IReadOnlyList<PropertyValue>? Items { get; init; }
    public IReadOnlyDictionary<string, PropertyValue>? Fields { get; init; }

    public static PropertyValue Null => new() { Kind = PropertyValueKind.Null };

    public static PropertyValue Bool(bool value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Bool,
            BoolValue = value,
        };

    public static PropertyValue Int(long value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Int,
            IntValue = value,
        };

    public static PropertyValue UInt(ulong value) => new() { Kind = PropertyValueKind.UInt, UIntValue = value };

    public static PropertyValue Float(double value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Float,
            FloatValue = value,
        };

    public static PropertyValue String(string? value) =>
        value is null
            ? Null
            : new()
            {
                Kind = PropertyValueKind.Value,
                Shape = ValueShape.String,
                StringValue = value,
            };

    public static PropertyValue Vector2(Vector2 value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Vec2,
            Vector2Value = value,
        };

    public static PropertyValue Vector3(Vector3 value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Vec3,
            Vector3Value = value,
        };

    public static PropertyValue Vector4(Vector4 value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Vec4,
            Vector4Value = value,
        };

    public static PropertyValue Quaternion(Quaternion value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Quat,
            QuaternionValue = value,
        };

    public static PropertyValue Color(Color value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Color,
            ColorValue = value,
        };

    public static PropertyValue Length(double value, string unit = "px") =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Length,
            FloatValue = value,
            StringValue = unit,
        };

    public static PropertyValue Asset(AssetId value, string? assetType = null) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Asset,
            AssetValue = value,
            TypeName = assetType,
        };

    public static PropertyValue Id(ulong value) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.Id,
            IdValue = value,
        };

    public static PropertyValue List(IReadOnlyList<PropertyValue> items) =>
        new()
        {
            Kind = PropertyValueKind.Value,
            Shape = ValueShape.List,
            Items = items.ToArray(),
        };

    public static PropertyValue Node(NodeRef value) => new() { Kind = PropertyValueKind.Node, NodeValue = value };

    public static PropertyValue Enum(string value, string enumType) =>
        new()
        {
            Kind = PropertyValueKind.Enum,
            StringValue = value,
            TypeName = enumType,
        };

    /// <summary>
    /// Selects a concrete <c>[Reference]</c> implementer (<see langword="null"/> clears the reference to null).
    /// </summary>
    public static PropertyValue Reference(ulong? concreteTypeId, string? declaredType = null) =>
        new()
        {
            Kind = PropertyValueKind.Reference,
            ConcreteTypeId = concreteTypeId,
            TypeName = declaredType,
        };

    /// <summary>An array value: one element per item, in order. The items are copied.</summary>
    public static PropertyValue Array(IReadOnlyList<PropertyValue> items) =>
        new() { Kind = PropertyValueKind.Array, Items = items.ToArray() };

    /// <summary>A table value: one member per field name. The fields are copied.</summary>
    public static PropertyValue Table(IReadOnlyDictionary<string, PropertyValue> fields) =>
        new()
        {
            Kind = PropertyValueKind.Table,
            Fields = fields.ToDictionary(pair => pair.Key, pair => pair.Value, StringComparer.Ordinal),
        };
}
