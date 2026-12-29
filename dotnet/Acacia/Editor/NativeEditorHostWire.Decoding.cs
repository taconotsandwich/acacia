using System.Numerics;
using System.Text.Json.Serialization;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Packages;
using Acacia.Editor.World;
using Acacia.Engine;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor;

internal static partial class NativeEditorHostWire
{
    private static EditorSession SessionValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EditorSession(
            RequiredString(fields, "projectPath"),
            RequiredString(fields, "projectName"),
            Version.Parse(RequiredString(fields, "engineVersion")),
            RequiredBool(fields, "isDirty"),
            RequiredEnum<PlayModeState>(fields, "playModeState")
        );
    }

    private static AssetInfo AssetInfoValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetInfo(
            AssetId.Parse(RequiredString(fields, "id")),
            RequiredString(fields, "name"),
            RequiredString(fields, "path"),
            RequiredString(fields, "typeName"),
            fields.TryGetValue("labels", out var labels)
                ? labels.AsList().Select(item => item.AsString()).ToArray()
                : Array.Empty<string>(),
            AssetStateFromHost(fields)
        );
    }

    private static AssetFolderInfo AssetFolderInfoValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetFolderInfo(
            RequiredString(fields, "path"),
            RequiredString(fields, "name"),
            (int)RequiredI64(fields, "assetCount"),
            (int)RequiredI64(fields, "childFolderCount")
        );
    }

    private static AssetSearchResult AssetSearchResultValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetSearchResult(
            RequiredList(fields, "assets").Select(AssetInfoValue).ToArray(),
            (int)RequiredI64(fields, "totalCount")
        );
    }

    private static AssetPreview AssetPreviewValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        var rawImage = RequiredValue(fields, "image");
        EditorImage? image = null;
        if (rawImage.Kind != EditorHostWireValueKind.Null)
        {
            var imageFields = rawImage.AsObject();
            ulong rawWidth = RequiredU64(imageFields, "width");
            ulong rawHeight = RequiredU64(imageFields, "height");
            if (rawWidth > int.MaxValue || rawHeight > int.MaxValue)
            {
                throw new InvalidOperationException("preview image dimensions exceed 32-bit integer range");
            }

            byte[] pixels = Convert.FromBase64String(RequiredString(imageFields, "pixelsBase64"));
            image = new EditorImage((int)rawWidth, (int)rawHeight, pixels);
        }

        ulong assetWidth = RequiredU64(fields, "width");
        ulong assetHeight = RequiredU64(fields, "height");
        if (assetWidth > int.MaxValue || assetHeight > int.MaxValue)
        {
            throw new InvalidOperationException("asset preview dimensions exceed 32-bit integer range");
        }

        return new AssetPreview(
            AssetId.Parse(RequiredString(fields, "asset")),
            (int)assetWidth,
            (int)assetHeight,
            image
        );
    }

    private static AssetDependencyInfo AssetDependencyInfoValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetDependencyInfo(
            AssetId.Parse(RequiredString(fields, "asset")),
            RequiredList(fields, "directDependencies").Select(item => AssetId.Parse(item.AsString())).ToArray(),
            RequiredList(fields, "referencedBy").Select(item => AssetId.Parse(item.AsString())).ToArray()
        );
    }

    private static AssetRefreshResult AssetRefreshResultValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetRefreshResult(
            (int)RequiredI64(fields, "assetCount"),
            (int)RequiredI64(fields, "staleCount"),
            (int)RequiredI64(fields, "importedCount")
        );
    }

    private static EditorJobStart EditorJobStartValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EditorJobStart(
            RequiredValue(fields, "jobId").Kind == EditorHostWireValueKind.Null
                ? null
                : RequiredString(fields, "jobId"),
            RequiredString(fields, "message")
        );
    }

    private static NodePose3D NodePose3DValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new NodePose3D(
            Vector3Value(fields["position"], "position"),
            QuaternionValue(fields["rotation"], "rotation"),
            Vector3Value(fields["scale"], "scale")
        );
    }

    private static NodePose2D NodePose2DValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new NodePose2D(
            Vector2Value(fields["position"], "position"),
            FiniteF32(fields["rotation"], "rotation"),
            Vector2Value(fields["scale"], "scale")
        );
    }

    private static ComponentTypeRef ComponentTypeRefValue(EditorHostWireValue value)
    {
        if (value.Kind == EditorHostWireValueKind.String)
        {
            var stableId = value.AsString();
            return new ComponentTypeRef(stableId, stableId);
        }

        var fields = value.AsObject();
        return new ComponentTypeRef(
            RequiredString(fields, "stableId"),
            OptionalString(fields, "displayName") ?? RequiredString(fields, "stableId")
        );
    }

    private static PropertyPath PropertyPathValue(EditorHostWireValue value) =>
        value.Kind == EditorHostWireValueKind.String
            ? new PropertyPath(value.AsString())
            : new PropertyPath(RequiredString(value.AsObject(), "value"));

    private static PropertyValue PropertyValueValue(EditorHostWireValue value, NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        var kind = RequiredEnum<PropertyValueKind>(fields, "kind");
        return kind switch
        {
            PropertyValueKind.Null => PropertyValue.Null,
            PropertyValueKind.Value => DecodeValue(RequiredValue(fields, "value"), OptionalString(fields, "typeName")),
            PropertyValueKind.UInt => PropertyValue.UInt(RequiredU64(fields, "uintValue")),
            PropertyValueKind.Node => PropertyValue.Node(RequiredNode(fields, "nodeValue")) with
            {
                TypeName = OptionalString(fields, "typeName"),
            },
            PropertyValueKind.Enum => PropertyValue.Enum(
                OptionalString(fields, "stringValue") ?? string.Empty,
                OptionalString(fields, "typeName") ?? string.Empty
            ),
            PropertyValueKind.Reference => new PropertyValue
            {
                Kind = PropertyValueKind.Reference,
                ReferenceId = OptionalU64(fields, "referenceId") ?? 0,
                ConcreteTypeId = OptionalU64(fields, "concreteTypeId"),
                TypeName = OptionalString(fields, "typeName"),
            },
            PropertyValueKind.Array => PropertyValue.Array(
                RequiredList(fields, "items").Select(item => PropertyValueValue(item, entities)).ToArray()
            ),
            PropertyValueKind.Table => PropertyValue.Table(
                RequiredValue(fields, "fields")
                    .AsObject()
                    .ToDictionary(
                        member => member.Key,
                        member => PropertyValueValue(member.Value, entities),
                        StringComparer.Ordinal
                    )
            ),
            _ => throw new InvalidOperationException($"unsupported property value kind '{kind}'"),
        };
    }

    private static PropertyValue DecodeValue(EditorHostWireValue value, string? typeName)
    {
        var fields = value.AsObject();
        if (fields.Count != 1)
        {
            throw new InvalidOperationException("property value object must contain a single shape entry");
        }
        var entry = fields.First();
        return entry.Key switch
        {
            "bool" => PropertyValue.Bool(entry.Value.AsBool()),
            "int" => PropertyValue.Int(entry.Value.AsI64()),
            "float" => PropertyValue.Float(FiniteF64(entry.Value, "float")),
            "vec2" => PropertyValue.Vector2(Vector2Value(entry.Value, "vec2")),
            "vec3" => PropertyValue.Vector3(Vector3Value(entry.Value, "vec3")),
            "vec4" => PropertyValue.Vector4(Vector4Value(entry.Value, "vec4")),
            "quat" => PropertyValue.Quaternion(QuaternionValue(entry.Value, "quat")),
            "color" => PropertyValue.Color(ColorValue(entry.Value, "color")),
            "length" => DecodeLengthValue(entry.Value),
            "asset" => PropertyValue.Asset(PropertyAssetReference(entry.Value.AsString()), typeName),
            "id" => PropertyValue.Id(entry.Value.AsU64()),
            "string" => PropertyValue.String(entry.Value.AsString()),
            "list" => PropertyValue.List(entry.Value.AsList().Select(item => DecodeValue(item, null)).ToArray()),
            _ => throw new InvalidOperationException($"unsupported property value shape '{entry.Key}'"),
        };
    }

    private static PropertyValue DecodeLengthValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        double amount = RequiredFiniteF64(fields, "value");
        string unit = RequiredString(fields, "unit") switch
        {
            "px" => "px",
            "percent" => "percent",
            var other => throw new InvalidOperationException($"unsupported length unit '{other}'"),
        };
        return PropertyValue.Length(amount, unit);
    }

    private static ComponentSchema ComponentSchemaValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ComponentSchema(
            ComponentTypeRefValue(RequiredValue(fields, "componentType")),
            RequiredString(fields, "displayName"),
            RequiredEnum<InspectorSchemaSource>(fields, "source"),
            RequiredBool(fields, "allowMultiple"),
            RequiredList(fields, "properties").Select(PropertySchemaValue).ToArray()
        );
    }

    private static PropertySchema PropertySchemaValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new PropertySchema(
            PropertyPathValue(RequiredValue(fields, "path")),
            RequiredString(fields, "displayName"),
            RequiredEnum<InspectorFieldKind>(fields, "kind"),
            RequiredString(fields, "typeName"),
            RequiredEnum<InspectorSchemaSource>(fields, "source"),
            RequiredBool(fields, "isReadOnly"),
            RequiredBool(fields, "isNullable"),
            OptionalString(fields, "group"),
            OptionalString(fields, "tooltip"),
            OptionalF64(fields, "min"),
            OptionalF64(fields, "max"),
            RequiredList(fields, "options").Select(PropertyOptionValue).ToArray()
        );
    }

    private static PropertyOption PropertyOptionValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new PropertyOption(
            RequiredString(fields, "value"),
            RequiredString(fields, "displayName"),
            OptionalU64(fields, "typeId")
        );
    }

    private static InspectorContext InspectorContextValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities
    )
    {
        var fields = value.AsObject();
        return new InspectorContext(
            RequiredList(fields, "nodes").Select(NodeValue).ToArray(),
            RequiredList(fields, "components").Select(item => InspectorComponentStateValue(item, entities)).ToArray(),
            RequiredU64(fields, "revision")
        );
    }

    private static PropertyBatch PropertyBatchValue(EditorHostWireValue value, NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        return new PropertyBatch(
            RequiredU64(fields, "revision"),
            RequiredList(fields, "values").Select(item => PropertyReadValue(item, entities)).ToArray()
        );
    }

    private static PropertyRead PropertyReadValue(EditorHostWireValue value, NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        return new PropertyRead(
            PropertyValueValue(RequiredValue(fields, "value"), entities),
            RequiredBool(fields, "hasMultipleValues")
        );
    }

    private static InspectorComponentState InspectorComponentStateValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities
    )
    {
        var fields = value.AsObject();
        return new InspectorComponentState(
            ComponentSchemaValue(RequiredValue(fields, "schema")),
            RequiredList(fields, "properties").Select(item => InspectorPropertyStateValue(item, entities)).ToArray()
        );
    }

    private static InspectorPropertyState InspectorPropertyStateValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities
    )
    {
        var fields = value.AsObject();
        return new InspectorPropertyState(
            PropertySchemaValue(RequiredValue(fields, "schema")),
            PropertyValueValue(RequiredValue(fields, "value"), entities),
            RequiredBool(fields, "hasMultipleValues"),
            RequiredBool(fields, "isOverridden")
        );
    }

    internal static BuildProfile BuildProfileValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new BuildProfile(
            new BuildProfileId(RequiredString(fields, "id")),
            RequiredString(fields, "name"),
            RequiredEnum<BuildTarget>(fields, "target"),
            RequiredEnum<BuildConfiguration>(fields, "configuration"),
            OptionalEnum(fields, "role", RuntimeRole.Client),
            RequiredString(fields, "outputPath"),
            RequiredString(fields, "startupNodeAsset"),
            RequiredBool(fields, "development"),
            OptionalBool(fields, "aot")
        );
    }

    internal static BuildReport BuildReportValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        IReadOnlyList<BuildStageTiming> stages =
            fields.TryGetValue("stages", out var rawStages) && rawStages.Kind != EditorHostWireValueKind.Null
                ? rawStages.AsList().Select(BuildStageTimingValue).ToArray()
                : Array.Empty<BuildStageTiming>();
        BundleSizeSummary? bundleSize =
            fields.TryGetValue("bundleSize", out var rawSize) && rawSize.Kind != EditorHostWireValueKind.Null
                ? BundleSizeSummaryValue(rawSize)
                : null;
        return new BuildReport(
            new BuildProfileId(RequiredString(fields, "profile")),
            RequiredEnum<BuildResultKind>(fields, "result"),
            RequiredString(fields, "outputPath"),
            OptionalString(fields, "executablePath"),
            RequiredDurationMillis(fields, "durationMs"),
            RequiredList(fields, "warnings").Select(item => item.AsString()).ToArray(),
            RequiredList(fields, "errors").Select(item => item.AsString()).ToArray(),
            stages,
            bundleSize
        );
    }

    private static BuildStageTiming BuildStageTimingValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new BuildStageTiming(
            RequiredString(fields, "stage"),
            RequiredString(fields, "component"),
            RequiredString(fields, "action"),
            RequiredDurationMillis(fields, "durationMs")
        );
    }

    private static BundleSizeSummary BundleSizeSummaryValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        IReadOnlyList<BundleSizeGroup> groups =
            fields.TryGetValue("groups", out var rawGroups) && rawGroups.Kind != EditorHostWireValueKind.Null
                ? rawGroups.AsList().Select(BundleSizeGroupValue).ToArray()
                : Array.Empty<BundleSizeGroup>();
        return new BundleSizeSummary(
            RequiredString(fields, "root"),
            RequiredU64(fields, "exeBytes"),
            OptionalU64(fields, "staticLibBytes"),
            RequiredU64(fields, "scriptsBytes"),
            RequiredU64(fields, "dataBytes"),
            groups,
            RequiredU64(fields, "otherBytes"),
            RequiredU64(fields, "totalBytes")
        );
    }

    private static BundleSizeGroup BundleSizeGroupValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new BundleSizeGroup(RequiredString(fields, "name"), RequiredU64(fields, "bytes"));
    }

    private static TimeSpan RequiredDurationMillis(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name)
    {
        double milliseconds = RequiredFiniteF64(fields, name);
        if (milliseconds < 0.0 || milliseconds > TimeSpan.MaxValue.TotalMilliseconds)
        {
            throw new ArgumentOutOfRangeException(
                name,
                milliseconds,
                $"field '{name}' must be a non-negative duration"
            );
        }

        return TimeSpan.FromMilliseconds(milliseconds);
    }

    // The Terrain2D shape outline decoding reads unnamed vector values.
    private static Vector2 Vector2Value(EditorHostWireValue value) => Vector2Value(value, "vector2");

    private static Vector2 Vector2Value(EditorHostWireValue value, string name) =>
        new(FiniteF32List(value, name, 2, 2));

    private static Vector3 Vector3Value(EditorHostWireValue value, string name) =>
        new(FiniteF32List(value, name, 3, 3));

    private static Vector4 Vector4Value(EditorHostWireValue value, string name) =>
        new(FiniteF32List(value, name, 4, 4));

    private static Quaternion QuaternionValue(EditorHostWireValue value, string name)
    {
        var values = FiniteF32List(value, name, 4, 4);
        return DataValueReader.NormalizeRotation(new Quaternion(values[0], values[1], values[2], values[3]), name);
    }

    private static Color ColorValue(EditorHostWireValue value, string name)
    {
        var fields = value.AsObject();
        return new Color(
            FiniteF32(RequiredValue(fields, "r"), name),
            FiniteF32(RequiredValue(fields, "g"), name),
            FiniteF32(RequiredValue(fields, "b"), name),
            FiniteF32(RequiredValue(fields, "a"), name)
        );
    }

    private static double FiniteF64(EditorHostWireValue value, string name)
    {
        double number = value.AsF64();
        return double.IsFinite(number)
            ? number
            : throw new InvalidOperationException($"field '{name}' must be a finite number");
    }

    private static float[] FiniteF32List(EditorHostWireValue value, string name, int least, int most)
    {
        var items = value.AsList();
        if (items.Count < least || items.Count > most)
        {
            throw new InvalidOperationException(
                least == most
                    ? $"field '{name}' requires {least} numbers, got {items.Count}"
                    : $"field '{name}' requires {least} to {most} numbers, got {items.Count}"
            );
        }

        var numbers = new float[items.Count];
        for (int index = 0; index < numbers.Length; index++)
        {
            numbers[index] = FiniteF32(items[index], name);
        }

        return numbers;
    }

    private static float FiniteF32(EditorHostWireValue value, string name)
    {
        float number = (float)value.AsF64();
        return float.IsFinite(number)
            ? number
            : throw new InvalidOperationException($"field '{name}' must be a finite number");
    }

    private static ConsoleLogEntry ConsoleLogEntryValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        var level = RequiredString(fields, "level") switch
        {
            "Warn" or "Warning" => ConsoleLogLevel.Warning,
            "Error" => ConsoleLogLevel.Error,
            _ => ConsoleLogLevel.Log,
        };
        return new ConsoleLogEntry(
            Id: 0,
            Timestamp: DateTimeOffset.UnixEpoch,
            Frame: 0,
            level,
            Category: RequiredString(fields, "source"),
            Message: RequiredString(fields, "message"),
            Source: RequiredString(fields, "source"),
            StackTrace: null
        );
    }

    private static ConsoleCommand ConsoleCommandValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ConsoleCommand(
            RequiredString(fields, "id"),
            RequiredString(fields, "displayName"),
            RequiredString(fields, "description"),
            RequiredString(fields, "usage")
        );
    }

    private static ConsoleCommandResult ConsoleCommandResultValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ConsoleCommandResult(RequiredBool(fields, "success"), RequiredString(fields, "message"));
    }

    private static ProfilerConfig ProfilerConfigValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ProfilerConfig(
            RequiredBool(fields, "enabled"),
            RequiredEnum<ProfilerDetailLevel>(fields, "detailLevel"),
            RequiredBool(fields, "gpuProfiling"),
            checked((int)RequiredU64(fields, "ringBufferCapacity"))
        );
    }

    private static PhaseTimings PhaseTimingsValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new PhaseTimings(
            RequiredF64(fields, "earlyUpdateUs"),
            RequiredF64(fields, "fixedUpdateUs"),
            RequiredF64(fields, "updateUs"),
            RequiredF64(fields, "lateUpdateUs"),
            RequiredF64(fields, "preRenderUs"),
            RequiredF64(fields, "renderUs"),
            RequiredF64(fields, "postRenderUs"),
            RequiredU64(fields, "fixedUpdateIterations")
        );
    }

    private static SystemTiming SystemTimingValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new SystemTiming(
            RequiredString(fields, "name"),
            RequiredString(fields, "phase"),
            RequiredF64(fields, "startUs"),
            RequiredF64(fields, "durationUs"),
            checked((int)RequiredU64(fields, "threadIndex")),
            RequiredBool(fields, "exclusive")
        );
    }

    private static SpanRecord SpanRecordValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new SpanRecord(
            RequiredString(fields, "name"),
            RequiredF64(fields, "startUs"),
            RequiredF64(fields, "durationUs"),
            checked((uint)RequiredU64(fields, "depth")),
            RequiredU64(fields, "threadId")
        );
    }

    private static CounterRecord CounterRecordValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new CounterRecord(RequiredString(fields, "name"), RequiredI64(fields, "value"));
    }

    private static GaugeRecord GaugeRecordValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new GaugeRecord(RequiredString(fields, "name"), RequiredF64(fields, "value"));
    }

    private static GpuPassTiming GpuPassTimingValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new GpuPassTiming(RequiredString(fields, "name"), RequiredF64(fields, "durationUs"));
    }

    private static ProfilerFrameSummary ProfilerFrameSummaryValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ProfilerFrameSummary(RequiredU64(fields, "frameNumber"), RequiredF64(fields, "totalUs"));
    }

    private static ProfilerFrame ProfilerFrameValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ProfilerFrame(
            RequiredU64(fields, "frameNumber"),
            RequiredF64(fields, "totalUs"),
            checked((uint)RequiredU64(fields, "droppedSpans")),
            PhaseTimingsValue(RequiredValue(fields, "phases")),
            RequiredList(fields, "systems").Select(SystemTimingValue).ToArray(),
            RequiredList(fields, "spans").Select(SpanRecordValue).ToArray(),
            RequiredList(fields, "counters").Select(CounterRecordValue).ToArray(),
            RequiredList(fields, "gauges").Select(GaugeRecordValue).ToArray(),
            RequiredList(fields, "gpuPasses").Select(GpuPassTimingValue).ToArray()
        );
    }

    private static ProfilerSnapshot ProfilerSnapshotValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        var target = RequiredEnum<ProfilerTarget>(fields, "target");
        var summaries = RequiredList(fields, "summaries").Select(ProfilerFrameSummaryValue).ToArray();
        var selected =
            fields.TryGetValue("selectedFrame", out var frame) && frame.Kind != EditorHostWireValueKind.Null
                ? ProfilerFrameValue(frame)
                : null;
        return new ProfilerSnapshot(target, summaries, selected);
    }

    private static EnginePackageState EnginePackageStateValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EnginePackageState(
            RequiredStringList(fields, "requested"),
            RequiredStringList(fields, "enabled"),
            RequiredValue(fields, "packages").AsList().Select(EnginePackageInfoValue).ToArray()
        );
    }

    private static EnginePackageSelection EnginePackageSelectionValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EnginePackageSelection(
            RequiredStringList(fields, "requested"),
            RequiredStringList(fields, "enabled")
        );
    }

    private static EnginePackageInfo EnginePackageInfoValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EnginePackageInfo(
            RequiredString(fields, "id"),
            RequiredString(fields, "displayName"),
            RequiredString(fields, "description"),
            RequiredBool(fields, "required"),
            RequiredStringList(fields, "requires"),
            RequiredBool(fields, "requested"),
            RequiredBool(fields, "enabled")
        );
    }

    private static WorldNodeInfo WorldNodeInfoValue(EditorHostWireValue value, NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        var node = RequiredNode(fields, "node");
        var children = fields.TryGetValue("children", out var rawChildren)
            ? rawChildren.AsList().Select(NodeValue).ToArray()
            : Array.Empty<NodeRef>();
        return new WorldNodeInfo(
            node,
            RequiredString(fields, "name"),
            OptionalNode(fields, "parent"),
            (int)RequiredI64(fields, "siblingIndex"),
            RequiredBool(fields, "isActive"),
            children
        );
    }

    private static AssetImporterDescriptor AssetImporterDescriptorValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetImporterDescriptor(
            RequiredString(fields, "id"),
            RequiredString(fields, "algorithmVersion"),
            RequiredString(fields, "package"),
            RequiredList(fields, "extensions").Select(item => item.AsString()).ToArray()
        );
    }

    private static AssetState AssetStateFromHost(IReadOnlyDictionary<string, EditorHostWireValue> fields)
    {
        var rawState = OptionalString(fields, "state") ?? OptionalString(fields, "lifecycleState");
        return rawState switch
        {
            "Loaded" or "Imported" => AssetState.Loaded,
            "Loading" or "Importing" => AssetState.Loading,
            "Failed" => AssetState.Failed,
            "Missing" => AssetState.Missing,
            _ => AssetState.NotLoaded,
        };
    }

    private static string RequiredString(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsString()
            : throw new InvalidOperationException($"missing string field '{name}'");

    private static string? OptionalString(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null ? value.AsString() : null;

    private static bool RequiredBool(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsBool()
            : throw new InvalidOperationException($"missing bool field '{name}'");

    private static bool? OptionalBool(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null ? value.AsBool() : null;

    private static T OptionalEnum<T>(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name, T fallback)
        where T : struct, Enum => fields.ContainsKey(name) ? RequiredEnum<T>(fields, name) : fallback;

    private static IReadOnlyList<string> RequiredStringList(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name
    ) =>
        fields.TryGetValue(name, out var value)
            ? value.AsList().Select(item => item.AsString()).ToArray()
            : throw new InvalidOperationException($"missing string list field '{name}'");

    // Protocol enums follow the authored enum rule: a declared name, its snake_case
    // form, or a declared integer value.
    private static T RequiredEnum<T>(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name)
        where T : struct, Enum
    {
        var value = RequiredValue(fields, name);
        return (T)
            DataValueReader.ToEnum(
                typeof(T),
                value.Kind switch
                {
                    EditorHostWireValueKind.String => value.AsString(),
                    EditorHostWireValueKind.I64 => value.AsI64(),
                    _ => value.Kind,
                },
                name
            );
    }

    private static EditorHostWireValue RequiredValue(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name
    ) =>
        fields.TryGetValue(name, out var value)
            ? value
            : throw new InvalidOperationException($"missing field '{name}'");

    private static long RequiredI64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsI64()
            : throw new InvalidOperationException($"missing integer field '{name}'");

    private static ulong RequiredU64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsU64()
            : throw new InvalidOperationException($"missing unsigned integer field '{name}'");

    private static double RequiredF64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsF64()
            : throw new InvalidOperationException($"missing number field '{name}'");

    private static double RequiredFiniteF64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name)
    {
        double number = RequiredF64(fields, name);
        return double.IsFinite(number)
            ? number
            : throw new InvalidOperationException($"field '{name}' must be a finite number");
    }

    private static Entity RequiredEntity(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name,
        NativeEditorHostEntityMap? entities
    ) =>
        fields.TryGetValue(name, out var value)
            ? EntityValue(value, entities)
            : throw new InvalidOperationException($"missing entity field '{name}'");

    private static NodeRef RequiredNode(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value)
            ? NodeValue(value)
            : throw new InvalidOperationException($"missing node field '{name}'");

    private static NodeRef? OptionalNode(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null ? NodeValue(value) : null;

    private static Entity? OptionalEntity(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name,
        NativeEditorHostEntityMap? entities
    ) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null
            ? EntityValue(value, entities)
            : null;

    private static AssetId PropertyAssetReference(string value) =>
        value.Length == 0 || (Guid.TryParse(value, out var guid) && guid == Guid.Empty)
            ? AssetId.Empty
            : AssetId.Parse(value);

    private static NodeRef NodeValue(EditorHostWireValue value) => new(value.AsString());

    private static WorldDocument WorldDocumentValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new WorldDocument(new WorldDocumentId(RequiredString(fields, "id")));
    }

    private static Entity EntityValue(EditorHostWireValue value, NativeEditorHostEntityMap? entities) =>
        entities?.ReferenceForHostId(value.AsString()) ?? default;

    private static IReadOnlyList<EditorHostWireValue> RequiredList(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name
    ) =>
        fields.TryGetValue(name, out var value)
            ? value.AsList()
            : throw new InvalidOperationException($"missing list field '{name}'");

    private static ulong? OptionalU64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null ? value.AsU64() : null;

    private static double? OptionalF64(IReadOnlyDictionary<string, EditorHostWireValue> fields, string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null ? value.AsF64() : null;

    internal static string WireName(EditorHostErrorKind kind) =>
        kind switch
        {
            EditorHostErrorKind.IO => "Io",
            _ => kind.ToString(),
        };

    private static EditorHostErrorKind MapErrorKind(string kind) =>
        kind switch
        {
            "MissingRoute" => EditorHostErrorKind.MissingRoute,
            "InvalidArguments" => EditorHostErrorKind.InvalidArguments,
            "Project" => EditorHostErrorKind.Project,
            "State" => EditorHostErrorKind.State,
            "Asset" => EditorHostErrorKind.Asset,
            "Validation" => EditorHostErrorKind.Validation,
            "ExternalTool" => EditorHostErrorKind.ExternalTool,
            "Io" => EditorHostErrorKind.IO,
            "HostFailure" => EditorHostErrorKind.HostFailure,
            _ => EditorHostErrorKind.HostFailure,
        };

    private sealed record WireRequest(
        [property: JsonPropertyName("api")] string Api,
        [property: JsonPropertyName("arguments")] IReadOnlyDictionary<string, EditorHostWireValue> Arguments
    );

    private sealed record WireResponse(
        [property: JsonPropertyName("value")] EditorHostWireValue? Value,
        [property: JsonPropertyName("error")] WireError? Error,
        [property: JsonPropertyName("message")] string Message,
        [property: JsonPropertyName("refreshHints")] IReadOnlyList<string> RefreshHints
    );

    private sealed record WireError(
        [property: JsonPropertyName("kind")] string Kind,
        [property: JsonPropertyName("message")] string Message
    );
}
