using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

/// <summary>
/// A typed property value. <see cref="Kind"/> says which of the other members hold it; the rest keep
/// their defaults. The factory methods build one.
/// </summary>
public readonly record struct PropertyValue
{
    public PropertyValueKind Kind { get; private init; }
    public bool BoolValue { get; private init; }
    public long IntValue { get; private init; }
    public ulong UIntValue { get; private init; }
    public double FloatValue { get; private init; }
    public string? StringValue { get; private init; }
    public Vector2 Vector2Value { get; private init; }
    public Vector3 Vector3Value { get; private init; }
    public Vector4 Vector4Value { get; private init; }
    public Quaternion QuaternionValue { get; private init; }
    public Color ColorValue { get; private init; }
    public NodeRef NodeValue { get; private init; }
    public AssetId AssetValue { get; private init; }
    public ulong IdValue { get; private init; }
    public ulong ReferenceId { get; private init; }
    public ulong? ConcreteTypeId { get; private init; }
    public string? TypeName { get; private init; }
    public IReadOnlyList<PropertyValue>? Items { get; private init; }
    public IReadOnlyDictionary<string, PropertyValue>? Fields { get; private init; }

    public static PropertyValue Null => new() { Kind = PropertyValueKind.Null };

    public static PropertyValue Bool(bool value) => new() { Kind = PropertyValueKind.Bool, BoolValue = value };

    public static PropertyValue Int(long value) => new() { Kind = PropertyValueKind.Int, IntValue = value };

    public static PropertyValue UInt(ulong value) => new() { Kind = PropertyValueKind.UInt, UIntValue = value };

    public static PropertyValue Float(double value) => new() { Kind = PropertyValueKind.Float, FloatValue = value };

    public static PropertyValue String(string? value) =>
        value is null ? Null : new() { Kind = PropertyValueKind.String, StringValue = value };

    public static PropertyValue Vector2(Vector2 value) =>
        new() { Kind = PropertyValueKind.Vector2, Vector2Value = value };

    public static PropertyValue Vector3(Vector3 value) =>
        new() { Kind = PropertyValueKind.Vector3, Vector3Value = value };

    public static PropertyValue Vector4(Vector4 value) =>
        new() { Kind = PropertyValueKind.Vector4, Vector4Value = value };

    public static PropertyValue Quaternion(Quaternion value) =>
        new() { Kind = PropertyValueKind.Quaternion, QuaternionValue = value };

    public static PropertyValue Color(Color value) => new() { Kind = PropertyValueKind.Color, ColorValue = value };

    public static PropertyValue Length(double value, string unit = "px") =>
        new()
        {
            Kind = PropertyValueKind.Length,
            FloatValue = value,
            StringValue = unit,
        };

    public static PropertyValue Asset(AssetId value, string? assetType = null) =>
        new()
        {
            Kind = PropertyValueKind.Asset,
            AssetValue = value,
            TypeName = assetType,
        };

    public static PropertyValue Id(ulong value) => new() { Kind = PropertyValueKind.Id, IdValue = value };

    /// <summary>
    /// A node, or the component of type <paramref name="componentType"/> on it when one is named.
    /// </summary>
    public static PropertyValue Node(NodeRef value, string? componentType = null) =>
        new()
        {
            Kind = PropertyValueKind.Node,
            NodeValue = value,
            TypeName = componentType,
        };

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

    internal static PropertyValue StoredReference(ulong referenceId, ulong? concreteTypeId, string? declaredType) =>
        Reference(concreteTypeId, declaredType) with
        {
            ReferenceId = referenceId,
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
