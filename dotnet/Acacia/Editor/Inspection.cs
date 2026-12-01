using System.Numerics;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Inspection;

public enum InspectorFieldKind
{
    Bool,
    Int,
    Float,
    String,
    Vector2,
    Vector3,
    Vector4,
    Quaternion,
    Color,
    Enum,
    Node,
    Asset,
    Object,
    Array,
}

public enum InspectorSchemaSource
{
    Generated,
    Reflection,
    Custom,
}

public enum PropertyValueKind
{
    Null,
    Value,
    Node,
    Enum,
    Array,
    Table,
}

/// <summary>Typed editor property value backed by canonical value shapes (no raw object payloads).</summary>
public readonly record struct PropertyValue
{
    public PropertyValueKind Kind { get; init; }
    public ValueShape? Shape { get; init; }
    public bool BoolValue { get; init; }
    public long IntValue { get; init; }
    public double FloatValue { get; init; }
    public string? TextValue { get; init; }
    public Vector2 Vector2Value { get; init; }
    public Vector3 Vector3Value { get; init; }
    public Vector4 Vector4Value { get; init; }
    public Quaternion QuaternionValue { get; init; }
    public Color ColorValue { get; init; }
    public NodeRef NodeValue { get; init; }
    public AssetId AssetValue { get; init; }
    public ulong IdValue { get; init; }
    public string? TypeName { get; init; }
    public IReadOnlyList<PropertyValue>? Items { get; init; }
    public IReadOnlyDictionary<string, PropertyValue>? Fields { get; init; }

    public static PropertyValue Null => new() { Kind = PropertyValueKind.Null };
    public static PropertyValue Bool(bool value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Bool, BoolValue = value };
    public static PropertyValue Int(long value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Int, IntValue = value };
    public static PropertyValue Float(double value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Float, FloatValue = value };
    public static PropertyValue String(string? value) =>
        value is null ? Null : new() { Kind = PropertyValueKind.Value, Shape = ValueShape.String, TextValue = value };
    public static PropertyValue Vector2(Vector2 value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Vec2, Vector2Value = value };
    public static PropertyValue Vector3(Vector3 value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Vec3, Vector3Value = value };
    public static PropertyValue Vector4(Vector4 value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Vec4, Vector4Value = value };
    public static PropertyValue Quaternion(Quaternion value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Quat, QuaternionValue = value };
    public static PropertyValue Color(Color value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Color, ColorValue = value };
    public static PropertyValue Length(double value, string unit = "px") =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Length, FloatValue = value, TextValue = unit };
    public static PropertyValue Asset(AssetId value, string? assetType = null) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Asset, AssetValue = value, TypeName = assetType };
    public static PropertyValue Id(ulong value) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.Id, IdValue = value };
    public static PropertyValue List(IReadOnlyList<PropertyValue> items) =>
        new() { Kind = PropertyValueKind.Value, Shape = ValueShape.List, Items = items.ToArray() };
    public static PropertyValue Node(NodeRef value) => new() { Kind = PropertyValueKind.Node, NodeValue = value };
    public static PropertyValue Enum(string value, string enumType) =>
        new() { Kind = PropertyValueKind.Enum, TextValue = value, TypeName = enumType };

    /// <summary>An array value: one element per item, in order. The items are copied.</summary>
    public static PropertyValue Array(IReadOnlyList<PropertyValue> items) =>
        new() { Kind = PropertyValueKind.Array, Items = items.ToArray() };

    /// <summary>A table value: one member per field name. The fields are copied.</summary>
    public static PropertyValue Table(IReadOnlyDictionary<string, PropertyValue> fields) => new()
    {
        Kind = PropertyValueKind.Table,
        Fields = fields.ToDictionary(pair => pair.Key, pair => pair.Value, StringComparer.Ordinal),
    };
}

public sealed record PropertyOption(string Value, string DisplayName);

public sealed record PropertySchema(
    PropertyPath Path,
    string DisplayName,
    InspectorFieldKind Kind,
    string TypeName,
    InspectorSchemaSource Source,
    bool IsReadOnly,
    bool IsNullable,
    string? Group,
    string? Tooltip,
    double? Min,
    double? Max,
    IReadOnlyList<PropertyOption> Options);

public sealed record ComponentSchema(
    ComponentTypeRef ComponentType,
    string DisplayName,
    InspectorSchemaSource Source,
    bool AllowMultiple,
    IReadOnlyList<PropertySchema> Properties);

public sealed record InspectorPropertyState(
    PropertySchema Schema,
    PropertyValue Value,
    bool HasMultipleValues,
    bool IsOverridden);

public sealed record InspectorComponentState(
    ComponentSchema Schema,
    IReadOnlyList<InspectorPropertyState> Properties);

public sealed record InspectorContext(
    IReadOnlyList<NodeRef> Nodes,
    IReadOnlyList<InspectorComponentState> Components);

/// <summary>Inspector schema and property-editing facade.</summary>
public static class Inspector
{
    public static InspectorContext Inspect(NodeRef node) =>
        EditorApi.Invoke<InspectorContext>(EditorRoutes.INSPECTION_INSPECTOR_INSPECT, EditorApi.Arg("node", node));

    public static InspectorContext Inspect(IReadOnlyList<NodeRef> nodes) =>
        EditorApi.Invoke<InspectorContext>(EditorRoutes.INSPECTION_INSPECTOR_INSPECT, EditorApi.Arg("nodes", nodes));

    public static IReadOnlyList<ComponentSchema> GetComponentSchemas(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<ComponentSchema>>(
            EditorRoutes.INSPECTION_INSPECTOR_GET_COMPONENT_SCHEMAS, EditorApi.Arg("node", node));

    public static IReadOnlyList<ComponentSchema> GetAttachableComponents(NodeRef node) =>
        EditorApi.Invoke<IReadOnlyList<ComponentSchema>>(
            EditorRoutes.INSPECTION_INSPECTOR_GET_ATTACHABLE_COMPONENTS, EditorApi.Arg("node", node));

    public static void AttachComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_ATTACH_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType));

    public static void RemoveComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_REMOVE_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType));

    public static PropertyValue GetValue(NodeRef node, ComponentTypeRef componentType, PropertyPath path) =>
        EditorApi.Invoke<PropertyValue>(
            EditorRoutes.INSPECTION_INSPECTOR_GET_VALUE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path));

    public static void SetValue(
        NodeRef node,
        ComponentTypeRef componentType,
        PropertyPath path,
        PropertyValue value) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_SET_VALUE,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path),
            EditorApi.Arg("value", value));

    public static void ResetComponent(NodeRef node, ComponentTypeRef componentType) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_RESET_COMPONENT,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType));

    public static void SetSectionEnabled(NodeRef node, string section, bool enabled) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_SET_SECTION_ENABLED,
            EditorApi.Arg("node", node),
            EditorApi.Arg("section", section),
            EditorApi.Arg("enabled", enabled));

    /// <summary>Revert a single overridden property on a node-asset instance back to
    /// the node-asset baseline. <paramref name="node"/> may be the instance root or
    /// any expanded descendant.</summary>
    public static void RevertProperty(
        NodeRef node,
        ComponentTypeRef componentType,
        PropertyPath path) =>
        EditorApi.Invoke(
            EditorRoutes.INSPECTION_INSPECTOR_REVERT_PROPERTY,
            EditorApi.Arg("node", node),
            EditorApi.Arg("componentType", componentType),
            EditorApi.Arg("path", path));

    /// <summary>Revert every override on the node-asset instance owning the node.</summary>
    public static void RevertAll(NodeRef node) =>
        EditorApi.Invoke(EditorRoutes.INSPECTION_INSPECTOR_REVERT_ALL, EditorApi.Arg("node", node));
}
