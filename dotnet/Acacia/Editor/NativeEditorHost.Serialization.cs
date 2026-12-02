using System.Numerics;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Launcher;
using Acacia.Editor.World;
using Acacia.Editor.Undo;
using Acacia.Editor.Viewports;
using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor;

internal static partial class NativeEditorHostWire
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        UnmappedMemberHandling = JsonUnmappedMemberHandling.Disallow,
        RespectRequiredConstructorParameters = true,
        Converters = { new EditorHostWireValueJsonConverter() },
    };

    public static string SerializeRequest(
        EditorHostRequest request,
        NativeEditorHostEntityMap? entities = null)
    {
        var wireRequest = new WireRequest(
            request.Api,
            ToWireArguments(request.Api, request.Arguments, entities));
        return JsonSerializer.Serialize(wireRequest, JsonOptions);
    }

    public static EditorHostResponse DeserializeResponse(
        string responseJson,
        Type? expectedType,
        NativeEditorHostEntityMap? entities = null)
    {
        WireResponse? response;
        try
        {
            response = JsonSerializer.Deserialize<WireResponse>(responseJson, JsonOptions);
        }
        catch (JsonException ex)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"Native editor host returned invalid response JSON: {ex.Message}");
        }

        if (response is null)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                "Native editor host returned an empty response.");
        }

        if (response.Error is not null)
        {
            return EditorHostResponse.Failure(
                MapErrorKind(response.Error.Kind),
                response.Error.Message);
        }

        if (expectedType is null)
        {
            return EditorHostResponse.Success();
        }

        try
        {
            return EditorHostResponse.Success(ToClrValue(response.Value, expectedType, entities));
        }
        catch (Exception ex) when (ex is ArgumentException or FormatException or InvalidOperationException)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidReturnType,
                $"Native editor host returned an invalid {expectedType.FullName}: {ex.Message}");
        }
    }

    private static IReadOnlyDictionary<string, EditorHostWireValue> ToWireArguments(
        string api,
        IReadOnlyDictionary<string, object?> arguments,
        NativeEditorHostEntityMap? entities)
    {
        var wireArguments = new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal);
        foreach (var (name, value) in arguments)
        {
            if (api == EditorRoutes.ASSETS_EDITOR_ASSETS_IMPORT
                && name == "options"
                && value is AssetImportOptions options)
            {
                wireArguments["force"] = EditorHostWireValue.Bool(options.Force);
                continue;
            }

            wireArguments[name] = FromClrValue(value, entities);
        }

        return wireArguments;
    }

    private static EditorHostWireValue FromClrValue(
        object? value,
        NativeEditorHostEntityMap? entities = null) =>
        value switch
        {
            null => EditorHostWireValue.Null(),
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_TERRAIN2D
            Acacia.Engine.Terrain2D.ShapePoint typed => ShapePointWireValue(typed),
            IReadOnlyList<Acacia.Engine.Terrain2D.ShapePoint> typed =>
                EditorHostWireValue.List(typed.Select(ShapePointWireValue).ToArray()),
            Vector2 typed => ToWireVector2(typed),
            IReadOnlyList<Vector2> typed => EditorHostWireValue.List(typed.Select(ToWireVector2).ToArray()),
#endif
            EditorOperation typed => OperationWireValue(typed, entities),
            bool typed => EditorHostWireValue.Bool(typed),
            string typed => EditorHostWireValue.String(typed),
            AssetId typed => EditorHostWireValue.String(typed.ToString()),
            NodeRef typed => EditorHostWireValue.String(typed.ToString()),
            WorldDocumentId typed => EditorHostWireValue.String(typed.ToString()),
            BuildProfileId typed => EditorHostWireValue.String(typed.ToString()),
            WorldDocument typed => EditorHostWireValue.String(typed.Id.ToString()),
            EntityRef typed => EditorHostWireValue.String(entities?.HostIdFor(typed) ?? typed.ToString()),
            ComponentTypeRef typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["stableId"] = EditorHostWireValue.String(typed.StableId ?? string.Empty),
                    ["displayName"] = EditorHostWireValue.String(typed.DisplayName ?? string.Empty),
                }),
            PropertyPath typed => EditorHostWireValue.String(typed.Value ?? string.Empty),
            ViewportId typed => EditorHostWireValue.String(typed.Value ?? string.Empty),
            ViewportTool typed => EditorHostWireValue.String(typed.Id ?? string.Empty),
            SnapSettings typed => EditorHostWireValue.Object(new Dictionary<string, EditorHostWireValue>
            {
                ["enabled"] = EditorHostWireValue.Bool(typed.Enabled),
                ["moveStep"] = EditorHostWireValue.F64(typed.MoveStep),
                ["rotateDegrees"] = EditorHostWireValue.F64(typed.RotateDegrees),
                ["scaleStep"] = EditorHostWireValue.F64(typed.ScaleStep),
            }),
            PropertyValue typed => PropertyValueWireValue(typed, entities),
            NodePose3D typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["position"] = ToWireVector3(typed.Position),
                    ["rotation"] = ToWireQuaternion(typed.Rotation),
                    ["scale"] = ToWireVector3(typed.Scale),
                }),
            NodePose2D typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["position"] = ToWireVector2(typed.Position),
                    ["rotation"] = EditorHostWireValue.F64(typed.Rotation),
                    ["scale"] = ToWireVector2(typed.Scale),
                }),
            Rect typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["x"] = EditorHostWireValue.F64(typed.X),
                    ["y"] = EditorHostWireValue.F64(typed.Y),
                    ["width"] = EditorHostWireValue.F64(typed.Width),
                    ["height"] = EditorHostWireValue.F64(typed.Height),
                }),
            NodeCreateOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["name"] = EditorHostWireValue.String(typed.Name),
                    ["parent"] = typed.Parent is { } parent
                        ? EditorHostWireValue.String(parent.ToString())
                        : EditorHostWireValue.Null(),
                    ["transform"] = typed.Transform is { } transform
                        ? FromClrValue(transform, entities)
                        : EditorHostWireValue.Null(),
                    ["dimension"] = EditorHostWireValue.String(NodeDimensionWireKey(typed.Dimension)),
                }),
            NodeDeleteOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["keepChildren"] = EditorHostWireValue.Bool(typed.KeepChildren),
                }),
            BuildProfile typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["id"] = EditorHostWireValue.String(typed.Id.ToString()),
                    ["name"] = EditorHostWireValue.String(typed.Name),
                    ["target"] = EditorHostWireValue.String(typed.Target.ToString()),
                    ["configuration"] = EditorHostWireValue.String(typed.Configuration.ToString()),
                    ["outputPath"] = EditorHostWireValue.String(typed.OutputPath),
                    ["startupNodeAsset"] = EditorHostWireValue.String(typed.StartupNodeAsset),
                    ["development"] = EditorHostWireValue.Bool(typed.Development),
                    ["aot"] = typed.Aot is { } aot
                        ? EditorHostWireValue.Bool(aot)
                        : EditorHostWireValue.Null(),
                }),
            BuildOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["clean"] = EditorHostWireValue.Bool(typed.Clean),
                    ["runAfterBuild"] = EditorHostWireValue.Bool(typed.RunAfterBuild),
                    ["waitForCompletion"] = EditorHostWireValue.Bool(typed.WaitForCompletion),
                }),
            ReparentOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["mode"] = EditorHostWireValue.String(typed.Mode.ToString()),
                    ["siblingIndex"] = typed.SiblingIndex is { } siblingIndex
                        ? EditorHostWireValue.I64(siblingIndex)
                        : EditorHostWireValue.Null(),
                }),
            AssetSearchQuery typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["text"] = EditorHostWireValue.String(typed.Text),
                    ["folder"] = typed.Folder is { } folder
                        ? EditorHostWireValue.String(folder)
                        : EditorHostWireValue.Null(),
                    ["typeName"] = typed.TypeName is { } typeName
                        ? EditorHostWireValue.String(typeName)
                        : EditorHostWireValue.Null(),
                    ["labels"] = typed.Labels is { } labels
                        ? EditorHostWireValue.List(labels.Select(EditorHostWireValue.String).ToArray())
                        : EditorHostWireValue.Null(),
                }),
            ConsoleLogFilter typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["minimumLevel"] = typed.MinimumLevel is { } minimumLevel
                        ? EditorHostWireValue.String(minimumLevel.ToString())
                        : EditorHostWireValue.Null(),
                    ["search"] = typed.Search is { } search
                        ? EditorHostWireValue.String(search)
                        : EditorHostWireValue.Null(),
                    ["category"] = typed.Category is { } category
                        ? EditorHostWireValue.String(category)
                        : EditorHostWireValue.Null(),
                    ["includeCollapsed"] = EditorHostWireValue.Bool(typed.IncludeCollapsed),
                }),
            ProfilerConfig typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["enabled"] = EditorHostWireValue.Bool(typed.Enabled),
                    ["detailLevel"] = EditorHostWireValue.String(typed.DetailLevel.ToString()),
                    ["gpuProfiling"] = EditorHostWireValue.Bool(typed.GpuProfiling),
                    ["ringBufferCapacity"] = EditorHostWireValue.I64(typed.RingBufferCapacity),
                }),
            ProfilerFrameRange typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["startFrame"] = EditorHostWireValue.U64(typed.StartFrame),
                    ["endFrame"] = EditorHostWireValue.U64(typed.EndFrame),
                }),
            LauncherSettings typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["defaultProjectDirectory"] = EditorHostWireValue.String(typed.DefaultProjectDirectory),
                    ["theme"] = EditorHostWireValue.String(typed.Theme.ToString()),
                }),
            NewProjectOptions typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["name"] = EditorHostWireValue.String(typed.Name),
                    ["location"] = EditorHostWireValue.String(typed.Location),
                    ["templateId"] = EditorHostWireValue.String(typed.TemplateId),
                }),
            IReadOnlyList<NodeRef> typed => EditorHostWireValue.List(
                typed.Select(node => EditorHostWireValue.String(node.ToString())).ToArray()),
            IReadOnlyList<EntityRef> typed => EditorHostWireValue.List(
                typed.Select(entity => EditorHostWireValue.String(
                    entities?.HostIdFor(entity) ?? entity.ToString())).ToArray()),
            IReadOnlyList<string> typed => EditorHostWireValue.List(
                typed.Select(EditorHostWireValue.String).ToArray()),
            IReadOnlyList<AssetFieldEdit> typed => EditorHostWireValue.List(
                typed.Select(AssetFieldEditValue).ToArray()),
            byte typed => EditorHostWireValue.U64(typed),
            ushort typed => EditorHostWireValue.U64(typed),
            uint typed => EditorHostWireValue.U64(typed),
            ulong typed => EditorHostWireValue.U64(typed),
            sbyte typed => EditorHostWireValue.I64(typed),
            short typed => EditorHostWireValue.I64(typed),
            int typed => EditorHostWireValue.I64(typed),
            long typed => EditorHostWireValue.I64(typed),
            float typed => EditorHostWireValue.F64(typed),
            double typed => EditorHostWireValue.F64(typed),
            Version typed => EditorHostWireValue.String(typed.ToString()),
            Enum typed => EditorHostWireValue.String(typed.ToString()),
            Type typed => EditorHostWireValue.String(typed.AssemblyQualifiedName ?? typed.FullName ?? typed.Name),
            AssetImportOptions typed => AssetImportOptionsValue(typed),
            AssetRefreshOptions typed => AssetRefreshOptionsValue(typed),
            IReadOnlyDictionary<string, string> typed => EditorHostWireValue.Object(
                typed.ToDictionary(
                    pair => pair.Key,
                    pair => EditorHostWireValue.String(pair.Value),
                    StringComparer.Ordinal)),
            _ => throw new NotSupportedException(
                $"Editor host argument type {value.GetType().FullName} is not supported by the native transport."),
        };

    private static EditorHostWireValue AssetFieldEditValue(AssetFieldEdit edit) =>
        EditorHostWireValue.Object(
            new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
            {
                ["path"] = EditorHostWireValue.String(edit.Path),
                ["value"] = edit.Value is { } value
                    ? EditorHostWireValue.String(value)
                    : EditorHostWireValue.Null(),
                ["op"] = edit.Op is { } op
                    ? EditorHostWireValue.String(op)
                    : EditorHostWireValue.Null(),
                ["index"] = edit.Index is { } index
                    ? EditorHostWireValue.I64(index)
                    : EditorHostWireValue.Null(),
                ["to"] = edit.To is { } to
                    ? EditorHostWireValue.I64(to)
                    : EditorHostWireValue.Null(),
            });

    private static EditorHostWireValue OperationWireValue(
        EditorOperation operation,
        NativeEditorHostEntityMap? entities)
    {
        (string Name, object? Value)[] arguments = operation switch
        {
            CreateNodeOperation edit => [("options", edit.Options)],
            DeleteNodeOperation edit => [("node", edit.Node), ("options", edit.Options)],
            RenameNodeOperation edit => [("node", edit.Node), ("previousName", edit.PreviousName), ("newName", edit.NewName)],
            ReparentNodeOperation edit => [("node", edit.Node), ("previousParent", edit.PreviousParent), ("newParent", edit.NewParent), ("options", edit.Options)],
            ReorderNodeOperation edit => [("node", edit.Node), ("previousSiblingIndex", edit.PreviousSiblingIndex), ("newSiblingIndex", edit.NewSiblingIndex)],
            SetNodeEnabledOperation edit => [("node", edit.Node), ("previousValue", edit.PreviousValue), ("newValue", edit.NewValue)],
            SetTransformOperation2D edit => [("node", edit.Node), ("previousValue", edit.PreviousValue), ("newValue", edit.NewValue)],
            SetTransformOperation3D edit => [("node", edit.Node), ("previousValue", edit.PreviousValue), ("newValue", edit.NewValue)],
            AttachComponentOperation edit => [("node", edit.Node), ("componentType", edit.ComponentType)],
            RemoveComponentOperation edit => [("node", edit.Node), ("componentType", edit.ComponentType)],
            SetPropertyOperation edit => [("node", edit.Node), ("componentType", edit.ComponentType), ("path", edit.Path), ("previousValue", edit.PreviousValue), ("newValue", edit.NewValue)],
            ImportAssetOperation edit => [("sourcePath", edit.SourcePath), ("options", edit.Options)],
            ReimportAssetOperation edit => [("asset", edit.Asset)],
            RenameAssetOperation edit => [("asset", edit.Asset), ("previousName", edit.PreviousName), ("newName", edit.NewName)],
            MoveAssetOperation edit => [("asset", edit.Asset), ("previousFolder", edit.PreviousFolder), ("newFolder", edit.NewFolder)],
            DeleteAssetOperation edit => [("asset", edit.Asset), ("path", edit.Path)],
            CreateFolderOperation edit => [("parent", edit.Parent), ("name", edit.Name)],
            DeleteFolderOperation edit => [("path", edit.Path)],
            SetAssetLabelsOperation edit => [("asset", edit.Asset), ("previousLabels", edit.PreviousLabels), ("newLabels", edit.NewLabels)],
            CustomEditorOperation edit => [("applyCommandId", edit.ApplyCommandId), ("revertCommandId", edit.RevertCommandId), ("arguments", edit.Arguments)],
            _ => throw new NotSupportedException($"Editor operation type {operation.GetType().FullName} is not supported by the native transport."),
        };
        var fields = arguments.ToDictionary(
            argument => argument.Name,
            argument => FromClrValue(argument.Value, entities),
            StringComparer.Ordinal);
        fields.Add("label", EditorHostWireValue.String(operation.Label));
        fields.Add("kind", EditorHostWireValue.String(operation.Kind.ToString()));
        return EditorHostWireValue.Object(fields);
    }

    private static EditorHostWireValue ToWireVector3(Vector3 value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.X),
            EditorHostWireValue.F64(value.Y),
            EditorHostWireValue.F64(value.Z),
        });

    private static EditorHostWireValue ToWireVector2(Vector2 value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.X),
            EditorHostWireValue.F64(value.Y),
        });

    private static EditorHostWireValue ToWireVector4(Vector4 value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.X),
            EditorHostWireValue.F64(value.Y),
            EditorHostWireValue.F64(value.Z),
            EditorHostWireValue.F64(value.W),
        });

    private static EditorHostWireValue ToWireQuaternion(Quaternion value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.X),
            EditorHostWireValue.F64(value.Y),
            EditorHostWireValue.F64(value.Z),
            EditorHostWireValue.F64(value.W),
        });

    // The lowercase serialized dimension key the host reads, matching the node
    // file format and behaviour manifest vocabulary exactly.
    private static string NodeDimensionWireKey(NodeDimension dimension) => dimension switch
    {
        NodeDimension.General => "general",
        NodeDimension.D2 => "2d",
        NodeDimension.D3 => "3d",
        _ => throw new ArgumentOutOfRangeException(nameof(dimension), dimension, "unknown node dimension"),
    };
}

internal enum EditorHostWireValueKind
{
    Null,
    Bool,
    I64,
    U64,
    F64,
    String,
    List,
    Object,
}

[JsonConverter(typeof(EditorHostWireValueJsonConverter))]
internal sealed class EditorHostWireValue
{
    private EditorHostWireValue(EditorHostWireValueKind kind, object? value)
    {
        Kind = kind;
        Value = value;
    }

    public EditorHostWireValueKind Kind { get; }

    public object? Value { get; }

    public static EditorHostWireValue Null() => new(EditorHostWireValueKind.Null, null);

    public static EditorHostWireValue Bool(bool value) => new(EditorHostWireValueKind.Bool, value);

    public static EditorHostWireValue I64(long value) => new(EditorHostWireValueKind.I64, value);

    public static EditorHostWireValue U64(ulong value) => new(EditorHostWireValueKind.U64, value);

    public static EditorHostWireValue F64(double value) => new(EditorHostWireValueKind.F64, value);

    public static EditorHostWireValue String(string value) => new(EditorHostWireValueKind.String, value);

    public static EditorHostWireValue List(IReadOnlyList<EditorHostWireValue> value) =>
        new(EditorHostWireValueKind.List, value);

    public static EditorHostWireValue Object(IReadOnlyDictionary<string, EditorHostWireValue> value) =>
        new(EditorHostWireValueKind.Object, value);

    public string AsString() =>
        Value as string
            ?? throw new InvalidOperationException($"expected string, got {Kind}");

    public bool AsBool() =>
        Value is bool typed
            ? typed
            : throw new InvalidOperationException($"expected bool, got {Kind}");

    public long AsI64() =>
        Value switch
        {
            long typed => typed,
            ulong typed when typed <= long.MaxValue => checked((long)typed),
            _ => throw new InvalidOperationException($"expected integer, got {Kind}"),
        };

    public ulong AsU64() =>
        Value switch
        {
            ulong typed => typed,
            long typed when typed >= 0 => checked((ulong)typed),
            _ => throw new InvalidOperationException($"expected unsigned integer, got {Kind}"),
        };

    public double AsF64() =>
        Value switch
        {
            double typed => typed,
            long typed => typed,
            ulong typed => typed,
            _ => throw new InvalidOperationException($"expected number, got {Kind}"),
        };

    public IReadOnlyList<EditorHostWireValue> AsList() =>
        Value as IReadOnlyList<EditorHostWireValue>
            ?? throw new InvalidOperationException($"expected list, got {Kind}");

    public IReadOnlyDictionary<string, EditorHostWireValue> AsObject() =>
        Value as IReadOnlyDictionary<string, EditorHostWireValue>
            ?? throw new InvalidOperationException($"expected object, got {Kind}");
}

internal sealed class EditorHostWireValueJsonConverter : JsonConverter<EditorHostWireValue>
{
    public override bool HandleNull => true;

    public override EditorHostWireValue Read(
        ref Utf8JsonReader reader,
        Type typeToConvert,
        JsonSerializerOptions options)
    {
        return reader.TokenType switch
        {
            JsonTokenType.Null => EditorHostWireValue.Null(),
            JsonTokenType.True => EditorHostWireValue.Bool(true),
            JsonTokenType.False => EditorHostWireValue.Bool(false),
            JsonTokenType.Number => ReadNumber(ref reader),
            JsonTokenType.String => EditorHostWireValue.String(reader.GetString() ?? string.Empty),
            JsonTokenType.StartArray => EditorHostWireValue.List(
                JsonSerializer.Deserialize<List<EditorHostWireValue>>(ref reader, options)
                    ?? throw new JsonException("Expected editor host list value.")),
            JsonTokenType.StartObject => EditorHostWireValue.Object(
                JsonSerializer.Deserialize<Dictionary<string, EditorHostWireValue>>(ref reader, options)
                    ?? throw new JsonException("Expected editor host object value.")),
            _ => throw new JsonException($"Unsupported editor host JSON token '{reader.TokenType}'."),
        };
    }

    private static EditorHostWireValue ReadNumber(ref Utf8JsonReader reader)
    {
        if (reader.TryGetInt64(out var signed))
        {
            return EditorHostWireValue.I64(signed);
        }

        if (reader.TryGetUInt64(out var unsigned))
        {
            return EditorHostWireValue.U64(unsigned);
        }

        return EditorHostWireValue.F64(reader.GetDouble());
    }

    public override void Write(
        Utf8JsonWriter writer,
        EditorHostWireValue value,
        JsonSerializerOptions options)
    {
        switch (value.Kind)
        {
            case EditorHostWireValueKind.Null:
                writer.WriteNullValue();
                break;
            case EditorHostWireValueKind.Bool:
                writer.WriteBooleanValue(value.AsBool());
                break;
            case EditorHostWireValueKind.I64:
                writer.WriteNumberValue(value.AsI64());
                break;
            case EditorHostWireValueKind.U64:
                writer.WriteNumberValue(value.AsU64());
                break;
            case EditorHostWireValueKind.F64:
                writer.WriteNumberValue((double)value.Value!);
                break;
            case EditorHostWireValueKind.String:
                writer.WriteStringValue(value.AsString());
                break;
            case EditorHostWireValueKind.List:
                JsonSerializer.Serialize(writer, value.AsList(), options);
                break;
            case EditorHostWireValueKind.Object:
                JsonSerializer.Serialize(writer, value.AsObject(), options);
                break;
            default:
                throw new JsonException($"Unsupported editor host value kind '{value.Kind}'.");
        }
    }
}
