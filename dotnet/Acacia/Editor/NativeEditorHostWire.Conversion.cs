using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Packages;
using Acacia.Editor.Viewports;
using Acacia.Editor.Windows;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor;

internal static partial class NativeEditorHostWire
{
    private static EditorHostWireValue ToWireColor(Color value) =>
        EditorHostWireValue.Object(
            new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
            {
                ["r"] = EditorHostWireValue.F64(value.R),
                ["g"] = EditorHostWireValue.F64(value.G),
                ["b"] = EditorHostWireValue.F64(value.B),
                ["a"] = EditorHostWireValue.F64(value.A),
            }
        );

    private static EditorHostWireValue PropertyValueWireValue(PropertyValue value, NativeEditorHostEntityMap? entities)
    {
        var fields = new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal);
        PropertyValueWireKind kind;
        switch (value.Kind)
        {
            case PropertyValueKind.Null:
                kind = PropertyValueWireKind.Null;
                break;
            case PropertyValueKind.UInt:
                kind = PropertyValueWireKind.UInt;
                fields["uintValue"] = EditorHostWireValue.U64(value.UIntValue);
                break;
            case PropertyValueKind.Node:
                kind = PropertyValueWireKind.Node;
                fields["nodeValue"] = EditorHostWireValue.String(value.NodeValue.ToString());
                if (value.TypeName is { } nodeTypeName)
                    fields["typeName"] = EditorHostWireValue.String(nodeTypeName);
                break;
            case PropertyValueKind.Enum:
                kind = PropertyValueWireKind.Enum;
                fields["stringValue"] = EditorHostWireValue.String(value.StringValue ?? string.Empty);
                if (value.TypeName is { } enumTypeName)
                    fields["typeName"] = EditorHostWireValue.String(enumTypeName);
                break;
            case PropertyValueKind.Reference:
                kind = PropertyValueWireKind.Reference;
                fields["concreteTypeId"] = value.ConcreteTypeId is { } concreteTypeId
                    ? EditorHostWireValue.U64(concreteTypeId)
                    : EditorHostWireValue.Null();
                if (value.TypeName is { } referenceTypeName)
                    fields["typeName"] = EditorHostWireValue.String(referenceTypeName);
                break;
            case PropertyValueKind.Array:
                kind = PropertyValueWireKind.Array;
                fields["items"] = EditorHostWireValue.List(
                    (value.Items ?? Array.Empty<PropertyValue>())
                        .Select(item => PropertyValueWireValue(item, entities))
                        .ToArray()
                );
                break;
            case PropertyValueKind.Table:
                kind = PropertyValueWireKind.Table;
                fields["fields"] = EditorHostWireValue.Object(
                    (value.Fields ?? new Dictionary<string, PropertyValue>(StringComparer.Ordinal)).ToDictionary(
                        member => member.Key,
                        member => PropertyValueWireValue(member.Value, entities),
                        StringComparer.Ordinal
                    )
                );
                break;
            default:
                kind = PropertyValueWireKind.Value;
                var (shape, payload) = CanonicalWireValue(value);
                fields["value"] = EditorHostWireValue.Object(
                    new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal) { [shape] = payload }
                );
                break;
        }
        return EditorHostWireValue.Object(fields);
    }

    private static (string Shape, EditorHostWireValue Payload) CanonicalWireValue(PropertyValue value) =>
        value.Kind switch
        {
            PropertyValueKind.Bool => ("bool", EditorHostWireValue.Bool(value.BoolValue)),
            PropertyValueKind.Int => ("int", EditorHostWireValue.I64(value.IntValue)),
            PropertyValueKind.Float => ("float", EditorHostWireValue.F64(value.FloatValue)),
            PropertyValueKind.String => ("string", EditorHostWireValue.String(value.StringValue ?? string.Empty)),
            PropertyValueKind.Vector2 => ("vec2", ToWireVector2(value.Vector2Value)),
            PropertyValueKind.Vector3 => ("vec3", ToWireVector3(value.Vector3Value)),
            PropertyValueKind.Vector4 => ("vec4", ToWireVector4(value.Vector4Value)),
            PropertyValueKind.Quaternion => ("quat", ToWireQuaternion(value.QuaternionValue)),
            PropertyValueKind.Color => ("color", ToWireColor(value.ColorValue)),
            PropertyValueKind.Length => (
                "length",
                EditorHostWireValue.Object(
                    new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                    {
                        ["value"] = EditorHostWireValue.F64(value.FloatValue),
                        ["unit"] = EditorHostWireValue.String(value.StringValue ?? "px"),
                    }
                )
            ),
            PropertyValueKind.Asset => ("asset", EditorHostWireValue.String(value.AssetValue.Value.ToString())),
            PropertyValueKind.Id => ("id", EditorHostWireValue.U64(value.IdValue)),
            _ => throw new InvalidOperationException($"unsupported property value kind '{value.Kind}'"),
        };

    private static EditorHostWireValue AssetImportOptionsValue(AssetImportOptions options)
    {
        var fields = new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
        {
            ["force"] = EditorHostWireValue.Bool(options.Force),
        };
        return EditorHostWireValue.Object(fields);
    }

    private static EditorHostWireValue AssetRefreshOptionsValue(AssetRefreshOptions options) =>
        EditorHostWireValue.Object(
            new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
            {
                ["mode"] = EditorHostWireValue.String(options.Mode.ToString()),
            }
        );

    private static object? ToClrValue(
        EditorHostWireValue? value,
        Type expectedType,
        NativeEditorHostEntityMap? entities
    )
    {
        if (value is null || value.Kind == EditorHostWireValueKind.Null)
        {
            if (!expectedType.IsValueType || Nullable.GetUnderlyingType(expectedType) is not null)
            {
                return null;
            }

            throw new InvalidOperationException("response was null");
        }

        var nonNullableExpectedType = Nullable.GetUnderlyingType(expectedType) ?? expectedType;
        if (nonNullableExpectedType == typeof(EditorHostWireValue))
        {
            return value;
        }
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
        if (TryTerrain2DValue(value, nonNullableExpectedType, out var terrainValue))
            return terrainValue;
        if (TrySpline2DValue(value, nonNullableExpectedType, out var splineValue))
            return splineValue;
#endif
        if (nonNullableExpectedType == typeof(string))
        {
            return value.AsString();
        }

        if (nonNullableExpectedType == typeof(ViewportTool))
        {
            return new ViewportTool(value.AsString());
        }

        if (nonNullableExpectedType == typeof(bool))
        {
            return value.AsBool();
        }

        if (nonNullableExpectedType == typeof(int))
        {
            return checked((int)value.AsI64());
        }

        if (nonNullableExpectedType == typeof(long))
        {
            return value.AsI64();
        }

        if (nonNullableExpectedType == typeof(ulong))
        {
            return value.AsU64();
        }

        if (nonNullableExpectedType == typeof(EditorRevision))
        {
            return new EditorRevision(value.AsString());
        }

        if (nonNullableExpectedType == typeof(AssetId))
        {
            return AssetId.Parse(value.AsString());
        }

        if (nonNullableExpectedType == typeof(NodeRef))
        {
            return NodeValue(value);
        }

        if (nonNullableExpectedType == typeof(NodeSnapshot))
        {
            return new NodeSnapshot(value);
        }

        if (nonNullableExpectedType == typeof(WorldDocumentId))
        {
            return new WorldDocumentId(value.AsString());
        }

        if (nonNullableExpectedType == typeof(WorldDocument))
        {
            return WorldDocumentValue(value);
        }

        if (nonNullableExpectedType == typeof(Entity))
        {
            return entities?.ReferenceForHostId(value.AsString()) ?? default;
        }

        if (nonNullableExpectedType == typeof(Version))
        {
            return Version.Parse(value.AsString());
        }

        if (nonNullableExpectedType == typeof(PlayModeState))
        {
            return DataValueReader.ParseEnum<PlayModeState>(value.AsString(), "value");
        }

        if (nonNullableExpectedType == typeof(ProfilerTarget))
        {
            return DataValueReader.ParseEnum<ProfilerTarget>(value.AsString(), "value");
        }

        if (nonNullableExpectedType == typeof(ProfilerDetailLevel))
        {
            return DataValueReader.ParseEnum<ProfilerDetailLevel>(value.AsString(), "value");
        }

        if (nonNullableExpectedType == typeof(EditorSession))
        {
            return SessionValue(value);
        }

        if (nonNullableExpectedType == typeof(NodePose3D))
        {
            return NodePose3DValue(value);
        }

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TILEMAP3D
        if (nonNullableExpectedType == typeof(Tilemap3D.Tilemap3DModelSource))
        {
            var fields = value.AsObject();
            return new Tilemap3D.Tilemap3DModelSource(fields["path"].AsString(), fields["source"].AsString());
        }
#endif

        if (nonNullableExpectedType == typeof(SnapSettings))
        {
            var fields = value.AsObject();
            return new SnapSettings(
                fields["enabled"].AsBool(),
                (float)fields["moveStep"].AsF64(),
                float.DegreesToRadians((float)fields["rotateDegrees"].AsF64()),
                (float)fields["scaleStep"].AsF64()
            );
        }

        if (nonNullableExpectedType == typeof(NodePose2D))
        {
            return NodePose2DValue(value);
        }

        if (nonNullableExpectedType == typeof(ComponentTypeRef))
        {
            return ComponentTypeRefValue(value);
        }

        if (nonNullableExpectedType == typeof(PropertyPath))
        {
            return PropertyPathValue(value);
        }

        if (nonNullableExpectedType == typeof(PropertyValue))
        {
            return PropertyValueValue(value, entities);
        }

        if (nonNullableExpectedType == typeof(ComponentSchema))
        {
            return ComponentSchemaValue(value);
        }

        if (nonNullableExpectedType == typeof(InspectorContext))
        {
            return InspectorContextValue(value, entities);
        }

        if (nonNullableExpectedType == typeof(PropertyBatch))
        {
            return PropertyBatchValue(value, entities);
        }

        if (nonNullableExpectedType == typeof(BuildReport))
        {
            return BuildReportValue(value);
        }

        if (nonNullableExpectedType == typeof(AssetInfo))
        {
            return AssetInfoValue(value);
        }

        if (nonNullableExpectedType == typeof(AssetSearchResult))
        {
            return AssetSearchResultValue(value);
        }

        if (nonNullableExpectedType == typeof(AssetPreview))
        {
            return AssetPreviewValue(value);
        }

        if (nonNullableExpectedType == typeof(AssetDependencyInfo))
        {
            return AssetDependencyInfoValue(value);
        }

        if (nonNullableExpectedType == typeof(AssetRefreshResult))
        {
            return AssetRefreshResultValue(value);
        }

        if (nonNullableExpectedType == typeof(EditorJobStart))
        {
            return EditorJobStartValue(value);
        }

        if (nonNullableExpectedType == typeof(ConsoleCommandResult))
        {
            return ConsoleCommandResultValue(value);
        }

        if (nonNullableExpectedType == typeof(ProfilerConfig))
        {
            return ProfilerConfigValue(value);
        }

        if (nonNullableExpectedType == typeof(ProfilerFrame))
        {
            return ProfilerFrameValue(value);
        }

        if (nonNullableExpectedType == typeof(ProfilerSnapshot))
        {
            return ProfilerSnapshotValue(value);
        }

        if (nonNullableExpectedType == typeof(EnginePackageState))
        {
            return EnginePackageStateValue(value);
        }

        if (nonNullableExpectedType == typeof(EnginePackageSelection))
        {
            return EnginePackageSelectionValue(value);
        }

        if (nonNullableExpectedType == typeof(EnginePackageInfo))
        {
            return EnginePackageInfoValue(value);
        }

        if (nonNullableExpectedType == typeof(WorldNodeInfo))
        {
            return WorldNodeInfoValue(value, entities);
        }

        if (expectedType == typeof(IReadOnlyList<AssetImporterDescriptor>))
        {
            return value.AsList().Select(AssetImporterDescriptorValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<AssetInfo>))
        {
            return value.AsList().Select(AssetInfoValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<AssetFolderInfo>))
        {
            return value.AsList().Select(AssetFolderInfoValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<WorldNodeInfo>))
        {
            return value.AsList().Select(item => WorldNodeInfoValue(item, entities)).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<ComponentSchema>))
        {
            return value.AsList().Select(ComponentSchemaValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<NodeRef>))
        {
            return value.AsList().Select(NodeValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<Entity>))
        {
            return value.AsList().Select(item => EntityValue(item, entities)).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<string>))
        {
            return value.AsList().Select(item => item.AsString()).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<ConsoleLogEntry>))
        {
            return value.AsList().Select(ConsoleLogEntryValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<ConsoleCommand>))
        {
            return value.AsList().Select(ConsoleCommandValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<ProfilerFrame>))
        {
            return value.AsList().Select(ProfilerFrameValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<EnginePackageInfo>))
        {
            return value.AsList().Select(EnginePackageInfoValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<CommandDescriptor>))
        {
            return value.AsList().Select(CommandDescriptorValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<MenuItemDescriptor>))
        {
            return value.AsList().Select(MenuItemDescriptorValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<ShortcutBinding>))
        {
            return value.AsList().Select(ShortcutBindingValue).ToArray();
        }

        throw new InvalidOperationException($"response type {expectedType.FullName} is not supported");
    }
}
