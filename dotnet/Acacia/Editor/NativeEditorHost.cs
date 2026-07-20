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

        if (EditorApi.IsApi(request.Api, typeof(EditorAssets), nameof(EditorAssets.Import))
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

        if (EditorApi.IsApi(request.Api, typeof(BuildPipeline), nameof(BuildPipeline.Build)))
        {
            return DispatchBuild(request);
        }

        var nativeResponse = DispatchNative(request);
        if (EditorApi.IsApi(
                request.Api,
                typeof(AssetImporterRegistry),
                nameof(AssetImporterRegistry.GetImporters))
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
            EditorApi.ApiName(typeof(ManagedAssetImporter), nameof(ManagedAssetImporter.Commit)),
            new Dictionary<string, object?>
            {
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
        var registerApi = EditorApi.ApiName(
            typeof(InspectorEditorRegistry),
            nameof(InspectorEditorRegistry.Register));
        var registeredEditorsApi = EditorApi.ApiName(
            typeof(InspectorEditorRegistry),
            nameof(InspectorEditorRegistry.GetRegisteredEditors));
        var invokeApi = EditorApi.ApiName(
            typeof(InspectorEditorRegistry),
            nameof(InspectorEditorRegistry.Invoke));
        try
        {
            if (request.Api == registerApi)
            {
                response = Register(request);
            }
            else if (request.Api == registeredEditorsApi)
            {
                response = EditorHostResponse.Success(
                    editors
                        .Values
                        .Select(editor => editor.Descriptor)
                        .OrderByDescending(descriptor => descriptor.Priority)
                        .ThenBy(descriptor => descriptor.Id, StringComparer.Ordinal)
                        .ToArray());
            }
            else if (request.Api == invokeApi)
            {
                response = Invoke(request);
            }
            else
            {
                response = EditorHostResponse.Success();
            }
        }
        catch (ArgumentException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
            return true;
        }

        return request.Api == registerApi
            || request.Api == registeredEditorsApi
            || request.Api == invokeApi;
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
