using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Assets;
using Acacia.Editor.Scene;
using Acacia.Engine;

namespace Acacia.Editor;

internal interface IEditorHostTransport
{
    string Dispatch(string requestJson);
}

internal sealed class NativeEditorHost : IEditorHost
{
    private readonly IEditorHostTransport transport;
    private readonly ManagedAssetExtensionRegistry managedAssetExtensions = new();
    private readonly ManagedEditorUiHost editorUi = new();
    private readonly ManagedEditorWindowHost editorWindows = new();
    private readonly NativeEditorHostEntityMap entities = new();

    public NativeEditorHost(IEditorHostTransport transport)
    {
        this.transport = transport ?? throw new ArgumentNullException(nameof(transport));
    }

    public EditorHostResponse Dispatch(EditorHostRequest request)
    {
        if (managedAssetExtensions.TryDispatch(request, out var managedResponse))
        {
            return managedResponse;
        }

        if (editorUi.TryDispatch(request, out var editorUiResponse))
        {
            return editorUiResponse;
        }

        if (editorWindows.TryDispatch(request, out var editorWindowResponse))
        {
            return editorWindowResponse;
        }

        if (request.Api == "Acacia.Editor.Assets.EditorAssets.Import"
            && managedAssetExtensions.TryRunImportForNativeCommit(
                request,
                out var managedImport,
                out var importResponse))
        {
            if (importResponse.Error is not null)
            {
                return importResponse;
            }

            var commitResponse = DispatchNative(ManagedImportCommitRequest(managedImport!));
            if (commitResponse.Error is not null)
            {
                return commitResponse;
            }

            managedAssetExtensions.RunPostprocessorsForCommittedImport(managedImport!);
            return commitResponse;
        }

        var nativeResponse = DispatchNative(request);
        if (request.Api == "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters"
            && request.ExpectedResultType == typeof(IReadOnlyList<AssetImporterDescriptor>))
        {
            return MergeImporterDescriptors(nativeResponse);
        }

        return nativeResponse;
    }

    private EditorHostResponse DispatchNative(EditorHostRequest request)
    {
        string requestJson;
        try
        {
            requestJson = NativeEditorHostWire.SerializeRequest(request, entities);
        }
        catch (Exception ex) when (ex is ArgumentException or InvalidOperationException or NotSupportedException)
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
        }

        string responseJson;
        try
        {
            responseJson = transport.Dispatch(requestJson);
        }
        catch (Exception ex) when (ex is InvalidOperationException or ExternalException)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"Native editor host dispatch failed: {ex.Message}");
        }

        return NativeEditorHostWire.DeserializeResponse(responseJson, request.ExpectedResultType, entities);
    }

    private static EditorHostRequest ManagedImportCommitRequest(ManagedAssetImportResult result) =>
        new(
            "Acacia.Editor.Assets.ManagedAssetImporter.Commit",
            new Dictionary<string, object?>
            {
                ["sourcePath"] = result.SourcePath,
                ["outputs"] = result.Outputs,
            },
            typeof(AssetId));

    private EditorHostResponse MergeImporterDescriptors(EditorHostResponse nativeResponse)
    {
        if (nativeResponse.Error is not null
            && nativeResponse.Error.Kind != EditorHostErrorKind.MissingRoute)
        {
            return nativeResponse;
        }

        var managedImporters = managedAssetExtensions.Importers;
        if (nativeResponse.Error?.Kind == EditorHostErrorKind.MissingRoute)
        {
            return EditorHostResponse.Success(managedImporters);
        }

        if (nativeResponse.Value is not IReadOnlyList<AssetImporterDescriptor> nativeImporters)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidReturnType,
                "Native importer registry did not return importer descriptors.");
        }

        return EditorHostResponse.Success(
            nativeImporters
                .Concat(managedImporters)
                .GroupBy(descriptor => descriptor.Id, StringComparer.Ordinal)
                .Select(group => group.Last())
                .OrderBy(descriptor => descriptor.Id, StringComparer.Ordinal)
                .ToArray());
    }
}

internal sealed class NativeEditorHostEntityMap
{
    private readonly Dictionary<string, EntityRef> byHostId = new(StringComparer.Ordinal);
    private readonly Dictionary<EntityRef, string> byEntity = new();
    private ulong nextSyntheticEntity = 1;

    public EntityRef ReferenceForHostId(string hostId)
    {
        if (byHostId.TryGetValue(hostId, out var existing))
        {
            return existing;
        }

        var entity = new EntityRef(new Entity { Bits = nextSyntheticEntity++ });
        byHostId[hostId] = entity;
        byEntity[entity] = hostId;
        return entity;
    }

    public string HostIdFor(EntityRef entity) =>
        byEntity.TryGetValue(entity, out var hostId)
            ? hostId
            : entity.ToString();
}

internal sealed class NativeEditorHostTransport : IEditorHostTransport, IDisposable
{
    private const string EditorLibName = "acacia_editor";

    private static readonly object ResolverGate = new();
    private static readonly Dictionary<string, string> RegisteredLibraryPaths = new(StringComparer.Ordinal);
    private static bool resolverInstalled;

    private nint host;
    private bool disposed;

    public NativeEditorHostTransport()
    {
        EnsureResolverInstalled();

        host = NativeMethods.acacia_editor_host_create();
        if (host == nint.Zero)
        {
            throw new InvalidOperationException("Native editor host creation returned a null pointer.");
        }
    }

    internal static IDisposable RegisterLibraryPathForTesting(string libraryPath)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(libraryPath);
        EnsureResolverInstalled();

        lock (ResolverGate)
        {
            RegisteredLibraryPaths[EditorLibName] = libraryPath;
        }

        return new RegisteredLibraryPath(EditorLibName, libraryPath);
    }

    public string Dispatch(string requestJson)
    {
        ObjectDisposedException.ThrowIf(disposed, this);

        var requestBytes = Encoding.UTF8.GetBytes(requestJson);
        var requestHandle = System.Runtime.InteropServices.GCHandle.Alloc(
            requestBytes,
            GCHandleType.Pinned);
        NativeBuffer response;
        try
        {
            response = NativeMethods.acacia_editor_host_dispatch_json(
                host,
                requestHandle.AddrOfPinnedObject(),
                (UIntPtr)requestBytes.Length);
        }
        finally
        {
            requestHandle.Free();
        }

        try
        {
            if (response.Ptr == nint.Zero || response.Len == UIntPtr.Zero)
            {
                return string.Empty;
            }

            var responseBytes = new byte[checked((int)response.Len)];
            Marshal.Copy(response.Ptr, responseBytes, 0, responseBytes.Length);
            return Encoding.UTF8.GetString(responseBytes);
        }
        finally
        {
            NativeMethods.acacia_editor_host_free_buffer(response);
        }
    }

    public void Dispose()
    {
        if (disposed)
        {
            return;
        }

        NativeMethods.acacia_editor_host_destroy(host);
        host = nint.Zero;
        disposed = true;
    }

    private static void EnsureResolverInstalled()
    {
        lock (ResolverGate)
        {
            if (resolverInstalled)
            {
                return;
            }

            NativeLibrary.SetDllImportResolver(
                typeof(NativeEditorHostTransport).Assembly,
                static (libraryName, _, _) => ResolveLibrary(libraryName));
            resolverInstalled = true;
        }
    }

    private static nint ResolveLibrary(string libraryName)
    {
        string? libraryPath;
        lock (ResolverGate)
        {
            RegisteredLibraryPaths.TryGetValue(libraryName, out libraryPath);
        }

        return libraryPath is null ? nint.Zero : NativeLibrary.Load(libraryPath);
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeBuffer
    {
        public nint Ptr;
        public UIntPtr Len;
    }

    private static partial class NativeMethods
    {
        [DllImport(EditorLibName, CallingConvention = CallingConvention.Cdecl)]
        internal static extern nint acacia_editor_host_create();

        [DllImport(EditorLibName, CallingConvention = CallingConvention.Cdecl)]
        internal static extern void acacia_editor_host_destroy(nint host);

        [DllImport(EditorLibName, CallingConvention = CallingConvention.Cdecl)]
        internal static extern NativeBuffer acacia_editor_host_dispatch_json(
            nint host,
            nint requestPtr,
            UIntPtr requestLen);

        [DllImport(EditorLibName, CallingConvention = CallingConvention.Cdecl)]
        internal static extern void acacia_editor_host_free_buffer(NativeBuffer buffer);
    }

    private sealed class RegisteredLibraryPath : IDisposable
    {
        private readonly string libraryName;
        private readonly string libraryPath;
        private bool disposed;

        public RegisteredLibraryPath(string libraryName, string libraryPath)
        {
            this.libraryName = libraryName;
            this.libraryPath = libraryPath;
        }

        public void Dispose()
        {
            if (disposed)
            {
                return;
            }

            lock (ResolverGate)
            {
                if (RegisteredLibraryPaths.TryGetValue(libraryName, out var registeredPath)
                    && registeredPath == libraryPath)
                {
                    RegisteredLibraryPaths.Remove(libraryName);
                }
            }

            disposed = true;
        }
    }
}

internal static class NativeEditorHostWire
{
    private static readonly JsonSerializerOptions JsonOptions = new()
    {
        Converters = { new EditorHostWireValueJsonConverter() },
    };

    public static string SerializeRequest(
        EditorHostRequest request,
        NativeEditorHostEntityMap? entities = null)
    {
        var wireRequest = new WireRequest(
            request.Api,
            ToWireArguments(request.Api, request.Arguments, entities),
            request.ExpectsResult);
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
            if (api == "Acacia.Editor.Assets.EditorAssets.Import"
                && name == "options"
                && value is AssetImportOptions options)
            {
                wireArguments["force"] = EditorHostWireValue.Bool(options.Force);
                if (!string.IsNullOrWhiteSpace(options.ImporterId))
                {
                    wireArguments["importerId"] = EditorHostWireValue.String(options.ImporterId);
                }

                if (options.Settings is not null)
                {
                    wireArguments["settings"] = EditorHostWireValue.Object(
                        options.Settings.ToDictionary(
                            pair => pair.Key,
                            pair => EditorHostWireValue.String(pair.Value),
                            StringComparer.Ordinal));
                }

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
            bool typed => EditorHostWireValue.Bool(typed),
            string typed => EditorHostWireValue.String(typed),
            AssetId typed => EditorHostWireValue.String(typed.ToString()),
            EntityRef typed => EditorHostWireValue.String(entities?.HostIdFor(typed) ?? typed.ToString()),
            ImportedAssetOutput typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["asset"] = EditorHostWireValue.String(typed.Asset.ToString()),
                    ["path"] = EditorHostWireValue.String(typed.Path),
                    ["typeName"] = EditorHostWireValue.String(typed.TypeName),
                }),
            IReadOnlyList<ImportedAssetOutput> typed => EditorHostWireValue.List(
                typed.Select(output => FromClrValue(output, entities)).ToArray()),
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
            IReadOnlyDictionary<string, string> typed => EditorHostWireValue.Object(
                typed.ToDictionary(
                    pair => pair.Key,
                    pair => EditorHostWireValue.String(pair.Value),
                    StringComparer.Ordinal)),
            _ => throw new NotSupportedException(
                $"Editor host argument type {value.GetType().FullName} is not supported by the native transport."),
        };

    private static EditorHostWireValue AssetImportOptionsValue(AssetImportOptions options)
    {
        var fields = new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
        {
            ["force"] = EditorHostWireValue.Bool(options.Force),
        };
        if (!string.IsNullOrWhiteSpace(options.ImporterId))
        {
            fields["importerId"] = EditorHostWireValue.String(options.ImporterId);
        }

        if (options.Settings is not null)
        {
            fields["settings"] = EditorHostWireValue.Object(
                options.Settings.ToDictionary(
                    pair => pair.Key,
                    pair => EditorHostWireValue.String(pair.Value),
                    StringComparer.Ordinal));
        }

        return EditorHostWireValue.Object(fields);
    }

    private static object? ToClrValue(
        EditorHostWireValue? value,
        Type expectedType,
        NativeEditorHostEntityMap? entities)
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
        if (nonNullableExpectedType == typeof(string))
        {
            return value.AsString();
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

        if (nonNullableExpectedType == typeof(AssetId))
        {
            return AssetId.Parse(value.AsString());
        }

        if (nonNullableExpectedType == typeof(EntityRef))
        {
            return entities?.ReferenceForHostId(value.AsString()) ?? default;
        }

        if (nonNullableExpectedType == typeof(Version))
        {
            return Version.Parse(value.AsString());
        }

        if (nonNullableExpectedType == typeof(PlayModeState))
        {
            return Enum.Parse<PlayModeState>(value.AsString(), ignoreCase: false);
        }

        if (nonNullableExpectedType == typeof(EditorSession))
        {
            return SessionValue(value);
        }

        if (nonNullableExpectedType == typeof(AssetInfo))
        {
            return AssetInfoValue(value);
        }

        if (nonNullableExpectedType == typeof(SceneNodeInfo))
        {
            return SceneNodeInfoValue(value, entities);
        }

        if (expectedType == typeof(IReadOnlyList<AssetImporterDescriptor>))
        {
            return value.AsList().Select(AssetImporterDescriptorValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<SceneNodeInfo>))
        {
            return value.AsList().Select(item => SceneNodeInfoValue(item, entities)).ToArray();
        }

        throw new InvalidOperationException($"response type {expectedType.FullName} is not supported");
    }

    private static EditorSession SessionValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EditorSession(
            RequiredString(fields, "projectPath"),
            RequiredString(fields, "projectName"),
            Version.Parse(RequiredString(fields, "engineVersion")),
            RequiredBool(fields, "isDirty"),
            Enum.Parse<PlayModeState>(RequiredString(fields, "playModeState")));
    }

    private static AssetInfo AssetInfoValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetInfo(
            AssetId.Parse(RequiredString(fields, "id")),
            RequiredString(fields, "name"),
            RequiredString(fields, "path"),
            RequiredString(fields, "typeName"),
            Array.Empty<string>(),
            AssetStateFromHost(fields));
    }

    private static SceneNodeInfo SceneNodeInfoValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        var entity = RequiredEntity(fields, "entity", entities);
        var children = fields.TryGetValue("children", out var rawChildren)
            ? rawChildren.AsList().Select(child => EntityValue(child, entities)).ToArray()
            : Array.Empty<EntityRef>();
        return new SceneNodeInfo(
            entity,
            RequiredString(fields, "name"),
            OptionalEntity(fields, "parent", entities),
            (int)RequiredI64(fields, "siblingIndex"),
            RequiredBool(fields, "isActive"),
            children);
    }

    private static AssetImporterDescriptor AssetImporterDescriptorValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetImporterDescriptor(
            RequiredString(fields, "id"),
            OptionalString(fields, "displayName") ?? RequiredString(fields, "id"),
            RequiredList(fields, "extensions").Select(item => item.AsString()).ToArray(),
            (int)(OptionalU64(fields, "version") ?? 1));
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

    private static string RequiredString(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsString()
            : throw new InvalidOperationException($"missing string field '{name}'");

    private static string? OptionalString(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null
            ? value.AsString()
            : null;

    private static bool RequiredBool(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsBool()
            : throw new InvalidOperationException($"missing bool field '{name}'");

    private static long RequiredI64(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsI64()
            : throw new InvalidOperationException($"missing integer field '{name}'");

    private static EntityRef RequiredEntity(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name,
        NativeEditorHostEntityMap? entities) =>
        fields.TryGetValue(name, out var value)
            ? EntityValue(value, entities)
            : throw new InvalidOperationException($"missing entity field '{name}'");

    private static EntityRef? OptionalEntity(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name,
        NativeEditorHostEntityMap? entities) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null
            ? EntityValue(value, entities)
            : null;

    private static EntityRef EntityValue(EditorHostWireValue value, NativeEditorHostEntityMap? entities) =>
        entities?.ReferenceForHostId(value.AsString()) ?? default;

    private static IReadOnlyList<EditorHostWireValue> RequiredList(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsList()
            : throw new InvalidOperationException($"missing list field '{name}'");

    private static ulong? OptionalU64(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null
            ? value.AsU64()
            : null;

    private static EditorHostErrorKind MapErrorKind(string kind) =>
        kind switch
        {
            "MissingRoute" => EditorHostErrorKind.MissingRoute,
            "InvalidArguments" or "Validation" => EditorHostErrorKind.InvalidArguments,
            _ => EditorHostErrorKind.HostFailure,
        };

    private sealed record WireRequest(
        [property: JsonPropertyName("api")] string Api,
        [property: JsonPropertyName("arguments")] IReadOnlyDictionary<string, EditorHostWireValue> Arguments,
        [property: JsonPropertyName("expects_result")] bool ExpectsResult);

    private sealed record WireResponse(
        [property: JsonPropertyName("value")] EditorHostWireValue? Value,
        [property: JsonPropertyName("error")] WireError? Error,
        [property: JsonPropertyName("message")] string Message,
        [property: JsonPropertyName("refresh_hints")] IReadOnlyList<string> RefreshHints);

    private sealed record WireError(
        [property: JsonPropertyName("kind")] string Kind,
        [property: JsonPropertyName("message")] string Message);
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

    public IReadOnlyList<EditorHostWireValue> AsList() =>
        Value as IReadOnlyList<EditorHostWireValue>
            ?? throw new InvalidOperationException($"expected list, got {Kind}");

    public IReadOnlyDictionary<string, EditorHostWireValue> AsObject() =>
        Value as IReadOnlyDictionary<string, EditorHostWireValue>
            ?? throw new InvalidOperationException($"expected object, got {Kind}");
}

internal sealed class EditorHostWireValueJsonConverter : JsonConverter<EditorHostWireValue>
{
    public override EditorHostWireValue Read(
        ref Utf8JsonReader reader,
        Type typeToConvert,
        JsonSerializerOptions options)
    {
        if (reader.TokenType == JsonTokenType.String)
        {
            var variant = reader.GetString();
            if (variant == "Null")
            {
                return EditorHostWireValue.Null();
            }
        }

        if (reader.TokenType != JsonTokenType.StartObject)
        {
            throw new JsonException("Expected editor host value variant object.");
        }

        reader.Read();
        if (reader.TokenType != JsonTokenType.PropertyName)
        {
            throw new JsonException("Expected editor host value variant name.");
        }

        var variantName = reader.GetString()
            ?? throw new JsonException("Expected editor host value variant name.");
        reader.Read();
        var value = variantName switch
        {
            "Bool" => EditorHostWireValue.Bool(reader.GetBoolean()),
            "I64" => EditorHostWireValue.I64(reader.GetInt64()),
            "U64" => EditorHostWireValue.U64(reader.GetUInt64()),
            "F64" => EditorHostWireValue.F64(reader.GetDouble()),
            "String" => EditorHostWireValue.String(reader.GetString() ?? string.Empty),
            "List" => EditorHostWireValue.List(
                JsonSerializer.Deserialize<List<EditorHostWireValue>>(ref reader, options)
                    ?? throw new JsonException("Expected editor host list value.")),
            "Object" => EditorHostWireValue.Object(
                JsonSerializer.Deserialize<Dictionary<string, EditorHostWireValue>>(ref reader, options)
                    ?? throw new JsonException("Expected editor host object value.")),
            _ => throw new JsonException($"Unknown editor host value variant '{variantName}'."),
        };

        reader.Read();
        if (reader.TokenType != JsonTokenType.EndObject)
        {
            throw new JsonException("Expected editor host value variant object to end.");
        }

        return value;
    }

    public override void Write(
        Utf8JsonWriter writer,
        EditorHostWireValue value,
        JsonSerializerOptions options)
    {
        if (value.Kind == EditorHostWireValueKind.Null)
        {
            writer.WriteStringValue("Null");
            return;
        }

        writer.WriteStartObject();
        switch (value.Kind)
        {
            case EditorHostWireValueKind.Bool:
                writer.WriteBoolean("Bool", value.AsBool());
                break;
            case EditorHostWireValueKind.I64:
                writer.WriteNumber("I64", value.AsI64());
                break;
            case EditorHostWireValueKind.U64:
                writer.WriteNumber("U64", value.AsU64());
                break;
            case EditorHostWireValueKind.F64:
                writer.WriteNumber("F64", (double)value.Value!);
                break;
            case EditorHostWireValueKind.String:
                writer.WriteString("String", value.AsString());
                break;
            case EditorHostWireValueKind.List:
                writer.WritePropertyName("List");
                JsonSerializer.Serialize(writer, value.AsList(), options);
                break;
            case EditorHostWireValueKind.Object:
                writer.WritePropertyName("Object");
                JsonSerializer.Serialize(writer, value.AsObject(), options);
                break;
            default:
                throw new JsonException($"Unsupported editor host value kind '{value.Kind}'.");
        }

        writer.WriteEndObject();
    }
}
