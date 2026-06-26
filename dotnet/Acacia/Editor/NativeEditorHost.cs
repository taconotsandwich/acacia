using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Numerics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using Acacia.Editor.Assets;
using Acacia.Editor.Build;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Inspection;
using Acacia.Editor.Launcher;
using Acacia.Editor.Packages;
using Acacia.Editor.World;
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
    private readonly ManagedEditorDeclarationHost editorDeclarations = new();
    private readonly ManagedEditorUiHost editorUi = new();
    private readonly ManagedEditorWindowHost editorWindows = new();
    private readonly ManagedInspectorEditorRegistry inspectorEditors = new();
    private readonly ManagedBuildProcessorRegistry buildProcessors = new();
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

        if (editorDeclarations.TryDispatch(request, out var declarationResponse))
        {
            return declarationResponse;
        }

        if (editorUi.TryDispatch(request, out var editorUiResponse))
        {
            return editorUiResponse;
        }

        if (editorWindows.TryDispatch(request, out var editorWindowResponse))
        {
            return editorWindowResponse;
        }

        if (inspectorEditors.TryDispatch(request, out var inspectorEditorResponse))
        {
            return inspectorEditorResponse;
        }

        if (buildProcessors.TryDispatch(request, out var buildProcessorResponse))
        {
            return buildProcessorResponse;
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

        if (request.Api == "Acacia.Editor.Build.BuildPipeline.Build")
        {
            return DispatchBuild(request);
        }

        var nativeResponse = DispatchNative(request);
        if (request.Api == "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters"
            && request.ExpectedResultType == typeof(IReadOnlyList<AssetImporterDescriptor>))
        {
            return MergeImporterDescriptors(nativeResponse);
        }

        return nativeResponse;
    }

    private EditorHostResponse DispatchBuild(EditorHostRequest request)
    {
        var profile = request.Arguments.TryGetValue("profile", out var rawProfile)
            && rawProfile is BuildProfile typedProfile
                ? typedProfile
                : null;
        if (profile is not null)
        {
            var preprocess = buildProcessors.RunPreprocess(profile);
            if (preprocess.Error is not null)
            {
                return preprocess;
            }
        }

        var response = DispatchNative(request);
        if (response.Error is not null || response.Value is not BuildReport report)
        {
            return response;
        }

        var postprocess = buildProcessors.RunPostprocess(report);
        return postprocess.Error is not null ? postprocess : response;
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

internal sealed class ManagedInspectorEditorRegistry
{
    private readonly Dictionary<string, RegisteredInspectorEditor> editors = new(StringComparer.Ordinal);

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                "Acacia.Editor.Inspection.InspectorEditorRegistry.Register" => Register(request),
                "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors" =>
                    EditorHostResponse.Success(
                        editors
                            .Values
                            .Select(editor => editor.Descriptor)
                            .OrderByDescending(descriptor => descriptor.Priority)
                            .ThenBy(descriptor => descriptor.Id, StringComparer.Ordinal)
                            .ToArray()),
                "Acacia.Editor.Inspection.InspectorEditorRegistry.Invoke" => Invoke(request),
                _ => EditorHostResponse.Success(),
            };
        }
        catch (ArgumentException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
            return true;
        }

        return request.Api is "Acacia.Editor.Inspection.InspectorEditorRegistry.Register"
            or "Acacia.Editor.Inspection.InspectorEditorRegistry.GetRegisteredEditors"
            or "Acacia.Editor.Inspection.InspectorEditorRegistry.Invoke";
    }

    private EditorHostResponse Register(EditorHostRequest request)
    {
        var descriptor = RequiredArgument<InspectorEditorDescriptor>(request, "descriptor");
        var factory = RequiredArgument<Delegate>(request, "factory");
        if (string.IsNullOrWhiteSpace(descriptor.Id))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                "Inspector editor descriptor id cannot be empty.");
        }

        editors[descriptor.Id] = new RegisteredInspectorEditor(descriptor, factory);
        return EditorHostResponse.Success();
    }

    private EditorHostResponse Invoke(EditorHostRequest request)
    {
        var id = RequiredArgument<string>(request, "id");
        var context = RequiredArgument<InspectorContext>(request, "context");
        if (!editors.TryGetValue(id, out var registration))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"No inspector editor is registered with id '{id}'.");
        }

        var editor = CreateEditor(registration);
        if (editor.CanEdit(context))
        {
            editor.OnInspectorGUI(context);
        }

        return EditorHostResponse.Success();
    }

    private static InspectorEditor CreateEditor(RegisteredInspectorEditor registration)
    {
        var value = registration.Factory.Method.Invoke(
            registration.Factory.Target,
            Array.Empty<object>());
        return value as InspectorEditor
            ?? throw new InvalidOperationException(
                $"Inspector editor factory for '{registration.Descriptor.Id}' returned {value?.GetType().FullName ?? "null"}.");
    }

    private static T RequiredArgument<T>(EditorHostRequest request, string name)
    {
        if (request.Arguments.TryGetValue(name, out var value) && value is T typed)
        {
            return typed;
        }

        throw new ArgumentException(
            $"Editor host route '{request.Api}' requires argument '{name}' of type {typeof(T).FullName}.");
    }

    private sealed record RegisteredInspectorEditor(InspectorEditorDescriptor Descriptor, Delegate Factory);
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

internal sealed partial class NativeEditorHostTransport : IEditorHostTransport, IDisposable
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
        [LibraryImport(EditorLibName)]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial nint acacia_editor_host_create();

        [LibraryImport(EditorLibName)]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial void acacia_editor_host_destroy(nint host);

        [LibraryImport(EditorLibName)]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial NativeBuffer acacia_editor_host_dispatch_json(
            nint host,
            nint requestPtr,
            UIntPtr requestLen);

        [LibraryImport(EditorLibName)]
        [UnmanagedCallConv(CallConvs = new[] { typeof(CallConvCdecl) })]
        internal static partial void acacia_editor_host_free_buffer(NativeBuffer buffer);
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
            PropertyValue typed => PropertyValueWireValue(typed, entities),
            InspectorEditorDescriptor typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["id"] = EditorHostWireValue.String(typed.Id),
                    ["componentType"] = FromClrValue(typed.ComponentType, entities),
                    ["displayName"] = EditorHostWireValue.String(typed.DisplayName),
                    ["priority"] = EditorHostWireValue.I64(typed.Priority),
                }),
            EditorTransform typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["position"] = ToWireVector3(typed.Position),
                    ["rotation"] = ToWireQuaternion(typed.Rotation),
                    ["scale"] = ToWireVector3(typed.Scale),
                }),
            EditorTransform2D typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["position"] = ToWireVector2(typed.Position),
                    ["rotation"] = EditorHostWireValue.F64(typed.Rotation),
                    ["scale"] = ToWireVector2(typed.Scale),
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
                    ["aot"] = EditorHostWireValue.Bool(typed.Aot),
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
            ImportedAssetOutput typed => EditorHostWireValue.Object(
                new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
                {
                    ["asset"] = EditorHostWireValue.String(typed.Asset.ToString()),
                    ["path"] = EditorHostWireValue.String(typed.Path),
                    ["typeName"] = EditorHostWireValue.String(typed.TypeName),
                }),
            IReadOnlyList<ImportedAssetOutput> typed => EditorHostWireValue.List(
                typed.Select(output => FromClrValue(output, entities)).ToArray()),
            IReadOnlyList<NodeRef> typed => EditorHostWireValue.List(
                typed.Select(node => EditorHostWireValue.String(node.ToString())).ToArray()),
            IReadOnlyList<EntityRef> typed => EditorHostWireValue.List(
                typed.Select(entity => EditorHostWireValue.String(
                    entities?.HostIdFor(entity) ?? entity.ToString())).ToArray()),
            IReadOnlyList<string> typed => EditorHostWireValue.List(
                typed.Select(EditorHostWireValue.String).ToArray()),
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

    private static EditorHostWireValue ToWireColor(Color value) =>
        EditorHostWireValue.List(new[]
        {
            EditorHostWireValue.F64(value.R),
            EditorHostWireValue.F64(value.G),
            EditorHostWireValue.F64(value.B),
            EditorHostWireValue.F64(value.A),
        });

    private static EditorHostWireValue PropertyValueWireValue(
        PropertyValue value,
        NativeEditorHostEntityMap? entities)
    {
        var fields = new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
        {
            ["kind"] = EditorHostWireValue.String(value.Kind.ToString()),
            ["boolValue"] = EditorHostWireValue.Bool(value.BoolValue),
            ["int64Value"] = EditorHostWireValue.I64(value.Int64Value),
            ["doubleValue"] = EditorHostWireValue.F64(value.DoubleValue),
            ["textValue"] = value.TextValue is { } text
                ? EditorHostWireValue.String(text)
                : EditorHostWireValue.Null(),
            ["vector2Value"] = ToWireVector2(value.Vector2Value),
            ["vector3Value"] = ToWireVector3(value.Vector3Value),
            ["vector4Value"] = ToWireVector4(value.Vector4Value),
            ["quaternionValue"] = ToWireQuaternion(value.QuaternionValue),
            ["colorValue"] = ToWireColor(value.ColorValue),
            ["nodeValue"] = EditorHostWireValue.String(value.NodeValue.ToString()),
            ["assetValue"] = EditorHostWireValue.String(value.AssetValue.ToString()),
            ["typeName"] = value.TypeName is { } typeName
                ? EditorHostWireValue.String(typeName)
                : EditorHostWireValue.Null(),
        };
        return EditorHostWireValue.Object(fields);
    }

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

    private static EditorHostWireValue AssetRefreshOptionsValue(AssetRefreshOptions options) =>
        EditorHostWireValue.Object(
            new Dictionary<string, EditorHostWireValue>(StringComparer.Ordinal)
            {
                ["mode"] = EditorHostWireValue.String(options.Mode.ToString()),
            });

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

        if (nonNullableExpectedType == typeof(NodeRef))
        {
            return NodeValue(value);
        }

        if (nonNullableExpectedType == typeof(WorldDocumentId))
        {
            return new WorldDocumentId(value.AsString());
        }

        if (nonNullableExpectedType == typeof(WorldDocument))
        {
            return WorldDocumentValue(value);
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

        if (nonNullableExpectedType == typeof(EditorTransform))
        {
            return EditorTransformValue(value);
        }

        if (nonNullableExpectedType == typeof(EditorTransform2D))
        {
            return EditorTransform2DValue(value);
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

        if (nonNullableExpectedType == typeof(InspectorEditorDescriptor))
        {
            return InspectorEditorDescriptorValue(value);
        }

        if (nonNullableExpectedType == typeof(BuildReport))
        {
            return BuildReportValue(value);
        }

        if (nonNullableExpectedType == typeof(AssetInfo))
        {
            return AssetInfoValue(value);
        }

        if (nonNullableExpectedType == typeof(LauncherSettings))
        {
            return LauncherSettingsValue(value);
        }

        if (nonNullableExpectedType == typeof(LauncherProjectStatus))
        {
            return LauncherProjectStatusValue(value);
        }

        if (nonNullableExpectedType == typeof(LauncherProjectInfo))
        {
            return LauncherProjectInfoValue(value);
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

        if (nonNullableExpectedType == typeof(ConsoleCommandResult))
        {
            return ConsoleCommandResultValue(value);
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

        if (expectedType == typeof(IReadOnlyList<LauncherProjectInfo>))
        {
            return value.AsList().Select(LauncherProjectInfoValue).ToArray();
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

        if (expectedType == typeof(IReadOnlyList<InspectorEditorDescriptor>))
        {
            return value.AsList().Select(InspectorEditorDescriptorValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<NodeRef>))
        {
            return value.AsList().Select(NodeValue).ToArray();
        }

        if (expectedType == typeof(IReadOnlyList<EntityRef>))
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

        if (expectedType == typeof(IReadOnlyList<EnginePackageInfo>))
        {
            return value.AsList().Select(EnginePackageInfoValue).ToArray();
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
            fields.TryGetValue("labels", out var labels)
                ? labels.AsList().Select(item => item.AsString()).ToArray()
                : Array.Empty<string>(),
            AssetStateFromHost(fields));
    }

    private static LauncherSettings LauncherSettingsValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new LauncherSettings(
            RequiredString(fields, "defaultProjectDirectory"),
            Enum.Parse<LauncherTheme>(RequiredString(fields, "theme")));
    }

    private static LauncherProjectStatus LauncherProjectStatusValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new LauncherProjectStatus(
            Enum.Parse<LauncherProjectStatusKind>(RequiredString(fields, "kind")),
            RequiredString(fields, "name"),
            RequiredString(fields, "engineVersion"),
            RequiredString(fields, "message"));
    }

    private static LauncherProjectInfo LauncherProjectInfoValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new LauncherProjectInfo(
            RequiredString(fields, "path"),
            RequiredString(fields, "name"),
            RequiredString(fields, "engineVersion"),
            DateTimeOffset.Parse(RequiredString(fields, "lastOpened")),
            Enum.Parse<LauncherProjectStatusKind>(RequiredString(fields, "status")));
    }

    private static AssetFolderInfo AssetFolderInfoValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetFolderInfo(
            RequiredString(fields, "path"),
            RequiredString(fields, "name"),
            (int)RequiredI64(fields, "assetCount"),
            (int)RequiredI64(fields, "childFolderCount"));
    }

    private static AssetSearchResult AssetSearchResultValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetSearchResult(
            RequiredList(fields, "assets").Select(AssetInfoValue).ToArray(),
            (int)RequiredI64(fields, "totalCount"));
    }

    private static AssetPreview AssetPreviewValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetPreview(
            AssetId.Parse(RequiredString(fields, "asset")),
            (int)RequiredI64(fields, "width"),
            (int)RequiredI64(fields, "height"),
            Texture: null);
    }

    private static AssetDependencyInfo AssetDependencyInfoValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetDependencyInfo(
            AssetId.Parse(RequiredString(fields, "asset")),
            RequiredList(fields, "directDependencies")
                .Select(item => AssetId.Parse(item.AsString()))
                .ToArray(),
            RequiredList(fields, "referencedBy")
                .Select(item => AssetId.Parse(item.AsString()))
                .ToArray());
    }

    private static AssetRefreshResult AssetRefreshResultValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new AssetRefreshResult(
            (int)RequiredI64(fields, "assetCount"),
            (int)RequiredI64(fields, "staleCount"),
            (int)RequiredI64(fields, "importedCount"));
    }

    private static EditorTransform EditorTransformValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EditorTransform(
            Vector3Value(fields["position"]),
            QuaternionValue(fields["rotation"]),
            Vector3Value(fields["scale"]));
    }

    private static EditorTransform2D EditorTransform2DValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EditorTransform2D(
            Vector2Value(fields["position"]),
            (float)fields["rotation"].AsF64(),
            Vector2Value(fields["scale"]));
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
            OptionalString(fields, "displayName") ?? RequiredString(fields, "stableId"));
    }

    private static PropertyPath PropertyPathValue(EditorHostWireValue value) =>
        value.Kind == EditorHostWireValueKind.String
            ? new PropertyPath(value.AsString())
            : new PropertyPath(RequiredString(value.AsObject(), "value"));

    private static PropertyValue PropertyValueValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        var kind = Enum.Parse<PropertyValueKind>(RequiredString(fields, "kind"));
        return kind switch
        {
            PropertyValueKind.Null => PropertyValue.Null,
            PropertyValueKind.Bool => PropertyValue.Bool(RequiredBool(fields, "boolValue")),
            PropertyValueKind.Int64 => PropertyValue.Int(RequiredI64(fields, "int64Value")),
            PropertyValueKind.Double => PropertyValue.Float(RequiredF64(fields, "doubleValue")),
            PropertyValueKind.String => PropertyValue.String(OptionalString(fields, "textValue") ?? string.Empty),
            PropertyValueKind.Vector2 => PropertyValue.Vector2(Vector2Value(RequiredValue(fields, "vector2Value"))),
            PropertyValueKind.Vector3 => PropertyValue.Vector3(Vector3Value(RequiredValue(fields, "vector3Value"))),
            PropertyValueKind.Vector4 => PropertyValue.Vector4(Vector4Value(RequiredValue(fields, "vector4Value"))),
            PropertyValueKind.Quaternion => PropertyValue.Quaternion(
                QuaternionValue(RequiredValue(fields, "quaternionValue"))),
            PropertyValueKind.Color => PropertyValue.Color(ColorValue(RequiredValue(fields, "colorValue"))),
            PropertyValueKind.Node => PropertyValue.Node(RequiredNode(fields, "nodeValue")),
            PropertyValueKind.Asset => PropertyValue.Asset(
                AssetId.Parse(RequiredString(fields, "assetValue")),
                OptionalString(fields, "typeName")),
            PropertyValueKind.Enum => PropertyValue.Enum(
                OptionalString(fields, "textValue") ?? string.Empty,
                OptionalString(fields, "typeName") ?? string.Empty),
            _ => throw new InvalidOperationException($"unsupported property value kind '{kind}'"),
        };
    }

    private static ComponentSchema ComponentSchemaValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ComponentSchema(
            ComponentTypeRefValue(RequiredValue(fields, "componentType")),
            RequiredString(fields, "displayName"),
            Enum.Parse<InspectorSchemaSource>(RequiredString(fields, "source")),
            RequiredBool(fields, "allowMultiple"),
            RequiredList(fields, "properties").Select(PropertySchemaValue).ToArray());
    }

    private static PropertySchema PropertySchemaValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new PropertySchema(
            PropertyPathValue(RequiredValue(fields, "path")),
            RequiredString(fields, "displayName"),
            Enum.Parse<InspectorFieldKind>(RequiredString(fields, "kind")),
            RequiredString(fields, "typeName"),
            Enum.Parse<InspectorSchemaSource>(RequiredString(fields, "source")),
            RequiredBool(fields, "isReadOnly"),
            RequiredBool(fields, "isNullable"),
            OptionalString(fields, "group"),
            OptionalString(fields, "tooltip"),
            OptionalF64(fields, "min"),
            OptionalF64(fields, "max"),
            RequiredList(fields, "options").Select(PropertyOptionValue).ToArray());
    }

    private static PropertyOption PropertyOptionValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new PropertyOption(
            RequiredString(fields, "value"),
            RequiredString(fields, "displayName"));
    }

    private static InspectorContext InspectorContextValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        return new InspectorContext(
            RequiredList(fields, "nodes").Select(NodeValue).ToArray(),
            RequiredList(fields, "components")
                .Select(item => InspectorComponentStateValue(item, entities))
                .ToArray());
    }

    private static InspectorComponentState InspectorComponentStateValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        return new InspectorComponentState(
            ComponentSchemaValue(RequiredValue(fields, "schema")),
            RequiredList(fields, "properties")
                .Select(item => InspectorPropertyStateValue(item, entities))
                .ToArray());
    }

    private static InspectorPropertyState InspectorPropertyStateValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities)
    {
        var fields = value.AsObject();
        return new InspectorPropertyState(
            PropertySchemaValue(RequiredValue(fields, "schema")),
            PropertyValueValue(RequiredValue(fields, "value"), entities),
            RequiredBool(fields, "hasMultipleValues"),
            RequiredBool(fields, "isOverridden"));
    }

    private static InspectorEditorDescriptor InspectorEditorDescriptorValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new InspectorEditorDescriptor(
            RequiredString(fields, "id"),
            ComponentTypeRefValue(RequiredValue(fields, "componentType")),
            RequiredString(fields, "displayName"),
            (int)RequiredI64(fields, "priority"));
    }

    private static BuildReport BuildReportValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new BuildReport(
            new BuildProfileId(RequiredString(fields, "profile")),
            Enum.Parse<BuildResultKind>(RequiredString(fields, "result")),
            RequiredString(fields, "outputPath"),
            TimeSpan.FromMilliseconds(RequiredF64(fields, "durationMs")),
            RequiredList(fields, "warnings").Select(item => item.AsString()).ToArray(),
            RequiredList(fields, "errors").Select(item => item.AsString()).ToArray());
    }

    private static Vector2 Vector2Value(EditorHostWireValue value)
    {
        var values = value.AsList();
        return new Vector2(
            (float)values[0].AsF64(),
            (float)values[1].AsF64());
    }

    private static Vector3 Vector3Value(EditorHostWireValue value)
    {
        var values = value.AsList();
        return new Vector3(
            (float)values[0].AsF64(),
            (float)values[1].AsF64(),
            (float)values[2].AsF64());
    }

    private static Vector4 Vector4Value(EditorHostWireValue value)
    {
        var values = value.AsList();
        return new Vector4(
            (float)values[0].AsF64(),
            (float)values[1].AsF64(),
            (float)values[2].AsF64(),
            (float)values[3].AsF64());
    }

    private static Quaternion QuaternionValue(EditorHostWireValue value)
    {
        var values = value.AsList();
        return new Quaternion(
            (float)values[0].AsF64(),
            (float)values[1].AsF64(),
            (float)values[2].AsF64(),
            (float)values[3].AsF64());
    }

    private static Color ColorValue(EditorHostWireValue value)
    {
        var values = value.AsList();
        return new Color(
            (float)values[0].AsF64(),
            (float)values[1].AsF64(),
            (float)values[2].AsF64(),
            (float)values[3].AsF64());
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
            StackTrace: null);
    }

    private static ConsoleCommand ConsoleCommandValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ConsoleCommand(
            RequiredString(fields, "id"),
            RequiredString(fields, "displayName"),
            RequiredString(fields, "description"),
            RequiredString(fields, "usage"));
    }

    private static ConsoleCommandResult ConsoleCommandResultValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new ConsoleCommandResult(
            RequiredBool(fields, "success"),
            RequiredString(fields, "message"));
    }

    private static EnginePackageState EnginePackageStateValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EnginePackageState(
            RequiredStringList(fields, "requested"),
            RequiredStringList(fields, "enabled"),
            RequiredValue(fields, "packages").AsList().Select(EnginePackageInfoValue).ToArray());
    }

    private static EnginePackageSelection EnginePackageSelectionValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new EnginePackageSelection(
            RequiredStringList(fields, "requested"),
            RequiredStringList(fields, "enabled"));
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
            RequiredBool(fields, "enabled"));
    }

    private static WorldNodeInfo WorldNodeInfoValue(
        EditorHostWireValue value,
        NativeEditorHostEntityMap? entities)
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

    private static IReadOnlyList<string> RequiredStringList(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsList().Select(item => item.AsString()).ToArray()
            : throw new InvalidOperationException($"missing string list field '{name}'");

    private static EditorHostWireValue RequiredValue(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? value
            : throw new InvalidOperationException($"missing field '{name}'");

    private static long RequiredI64(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsI64()
            : throw new InvalidOperationException($"missing integer field '{name}'");

    private static double RequiredF64(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? value.AsF64()
            : throw new InvalidOperationException($"missing number field '{name}'");

    private static EntityRef RequiredEntity(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name,
        NativeEditorHostEntityMap? entities) =>
        fields.TryGetValue(name, out var value)
            ? EntityValue(value, entities)
            : throw new InvalidOperationException($"missing entity field '{name}'");

    private static NodeRef RequiredNode(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value)
            ? NodeValue(value)
            : throw new InvalidOperationException($"missing node field '{name}'");

    private static NodeRef? OptionalNode(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null
            ? NodeValue(value)
            : null;

    private static EntityRef? OptionalEntity(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name,
        NativeEditorHostEntityMap? entities) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null
            ? EntityValue(value, entities)
            : null;

    private static NodeRef NodeValue(EditorHostWireValue value) => new(value.AsString());

    private static WorldDocument WorldDocumentValue(EditorHostWireValue value)
    {
        var fields = value.AsObject();
        return new WorldDocument(new WorldDocumentId(RequiredString(fields, "id")));
    }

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

    private static double? OptionalF64(
        IReadOnlyDictionary<string, EditorHostWireValue> fields,
        string name) =>
        fields.TryGetValue(name, out var value) && value.Kind != EditorHostWireValueKind.Null
            ? value.AsF64()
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
