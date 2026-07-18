using System.Reflection;
using System.Threading;
using Acacia.Editor.Assets;
using Acacia.Engine;

namespace Acacia.Editor;

internal sealed class ManagedAssetExtensionRegistry
{
    private const string RegisterImporterApi = "Acacia.Editor.Assets.AssetImporterRegistry.Register";
    private const string RegisterPostprocessorApi = "Acacia.Editor.Assets.AssetPostprocessorRegistry.Register";
    private const string GetPostprocessorsApi = "Acacia.Editor.Assets.AssetPostprocessorRegistry.GetRegisteredPostprocessors";
    private const string InvokeImporterApi = "Acacia.Editor.Assets.ManagedAssetImporter.Invoke";
    private const string PreprocessAssetApi = "Acacia.Editor.Assets.ManagedAssetPostprocessor.OnPreprocessAsset";
    private const string PostprocessAssetApi = "Acacia.Editor.Assets.ManagedAssetPostprocessor.OnPostprocessAsset";
    private const string PostprocessAllAssetsApi = "Acacia.Editor.Assets.ManagedAssetPostprocessor.OnPostprocessAllAssets";
    private const string AddDependencyApi = "Acacia.Editor.Assets.AssetImportContext.AddDependency";
    private const string AddOutputApi = "Acacia.Editor.Assets.AssetImportContext.AddOutput";
    private const string SetMetadataApi = "Acacia.Editor.Assets.AssetImportContext.SetMetadata";

    private readonly Dictionary<string, ManagedImporterRegistration> importersById = new(StringComparer.Ordinal);
    private readonly Dictionary<Type, ManagedPostprocessorRegistration> postprocessorsByType = new();
    private readonly AsyncLocal<ManagedAssetImportInvocation?> activeImport = new();

    public IReadOnlyList<AssetImporterDescriptor> Importers =>
        importersById.Values
            .OrderBy(registration => registration.Descriptor.Id, StringComparer.Ordinal)
            .Select(registration => registration.Descriptor)
            .ToArray();

    public IReadOnlyList<Type> Postprocessors =>
        postprocessorsByType.Keys
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                RegisterImporterApi => RegisterImporter(request),
                RegisterPostprocessorApi => RegisterPostprocessor(request),
                GetPostprocessorsApi => EditorHostResponse.Success(Postprocessors),
                InvokeImporterApi => InvokeImporter(request),
                PreprocessAssetApi => RunPreprocessorsRoute(request),
                PostprocessAssetApi => RunPostprocessorsRoute(request),
                PostprocessAllAssetsApi => RunPostprocessAllRoute(request),
                AddDependencyApi => CaptureDependency(request),
                AddOutputApi => CaptureOutput(request),
                SetMetadataApi => CaptureMetadata(request),
                _ => null,
            } ?? EditorHostResponse.Success();
        }
        catch (Exception ex) when (IsManagedExtensionException(ex))
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.HostFailure, Unwrap(ex).Message);
            return true;
        }

        return request.Api is RegisterImporterApi
            or RegisterPostprocessorApi
            or GetPostprocessorsApi
            or InvokeImporterApi
            or PreprocessAssetApi
            or PostprocessAssetApi
            or PostprocessAllAssetsApi
            or AddDependencyApi
            or AddOutputApi
            or SetMetadataApi
            || response.Error is not null;
    }

    private EditorHostResponse RegisterImporter(EditorHostRequest request)
    {
        try
        {
            var importerType = RequiredArgument<Type>(request, "importerType");
            var factory = RequiredArgument<Delegate>(request, "factory");
            if (!typeof(AssetImporter).IsAssignableFrom(importerType))
            {
                return EditorHostResponse.Failure(
                    EditorHostErrorKind.InvalidArguments,
                    $"Importer type '{importerType.FullName}' does not inherit AssetImporter.");
            }

            var descriptor = CreateImporter(factory).Descriptor;
            ValidateImporterDescriptor(descriptor, importerType);
            var registration = new ManagedImporterRegistration(importerType, descriptor, factory);
            if (importersById.TryGetValue(descriptor.Id, out var existing)
                && existing.ImporterType != importerType)
            {
                return EditorHostResponse.Failure(
                    EditorHostErrorKind.InvalidArguments,
                    $"Importer id '{descriptor.Id}' is already registered by {existing.ImporterType.FullName}.");
            }

            importersById[descriptor.Id] = registration;
            return EditorHostResponse.Success();
        }
        catch (Exception ex) when (IsManagedExtensionException(ex))
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.HostFailure, ex.Message);
        }
    }

    private EditorHostResponse RegisterPostprocessor(EditorHostRequest request)
    {
        try
        {
            var postprocessorType = RequiredArgument<Type>(request, "postprocessorType");
            var factory = RequiredArgument<Delegate>(request, "factory");
            if (!typeof(AssetPostprocessor).IsAssignableFrom(postprocessorType))
            {
                return EditorHostResponse.Failure(
                    EditorHostErrorKind.InvalidArguments,
                    $"Postprocessor type '{postprocessorType.FullName}' does not inherit AssetPostprocessor.");
            }

            CreatePostprocessor(factory);
            postprocessorsByType[postprocessorType] =
                new ManagedPostprocessorRegistration(postprocessorType, factory);
            return EditorHostResponse.Success();
        }
        catch (Exception ex) when (IsManagedExtensionException(ex))
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.HostFailure, ex.Message);
        }
    }

    public bool TryRunImportForNativeCommit(
        EditorHostRequest request,
        out ManagedAssetImportResult? result,
        out EditorHostResponse response)
    {
        result = null;
        response = EditorHostResponse.Success();
        if (!request.Arguments.TryGetValue("path", out var rawPath) || rawPath is not string path)
        {
            response = EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                "Managed asset import requires string argument 'path'.");
            return true;
        }

        var options = request.Arguments.TryGetValue("options", out var rawOptions)
            && rawOptions is AssetImportOptions typedOptions
                ? typedOptions
                : default;
        var registration = ResolveImporter(path, options.ImporterId);
        if (registration is null)
        {
            return false;
        }

        var importResponse = RunImporter(registration, path, options, runPostprocessors: false);
        if (importResponse.Error is not null)
        {
            response = importResponse;
            return true;
        }

        if (importResponse.Value is not ManagedAssetImportResult importResult)
        {
            response = EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                "Managed importer returned an invalid result.");
            return true;
        }

        if (importResult.Outputs.Count == 0)
        {
            response = EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"Managed importer '{registration.Descriptor.Id}' did not add an output.");
            return true;
        }

        result = importResult;
        return true;
    }

    private EditorHostResponse InvokeImporter(EditorHostRequest request)
    {
        var path = RequiredString(request, "sourcePath");
        var importerId = RequiredString(request, "importerId");
        var options = request.Arguments.TryGetValue("options", out var rawOptions)
            && rawOptions is AssetImportOptions typedOptions
                ? typedOptions
                : new AssetImportOptions(ImporterId: importerId);
        var registration = ResolveImporter(path, importerId);
        if (registration is null)
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.MissingRoute,
                $"Managed importer '{importerId}' is not registered.");
        }

        return RunImporter(registration, path, options, runPostprocessors: true);
    }

    public EditorHostResponse RunPostprocessorsForCommittedImport(ManagedAssetImportResult result)
    {
        var postprocessors = RunPostprocessors(result.Outputs.Select(OutputToAssetInfo).ToArray());
        if (postprocessors.Error is not null)
        {
            return postprocessors;
        }

        var changes = result.Outputs
            .Select(output => new AssetChangeEvent(AssetChangeKind.Imported, output.Asset, output.Path))
            .ToArray();
        return RunPostprocessAll(changes);
    }

    private EditorHostResponse RunImporter(
        ManagedImporterRegistration registration,
        string path,
        AssetImportOptions options,
        bool runPostprocessors)
    {
        var preprocessors = RunPreprocessors(path);
        if (preprocessors.Error is not null)
        {
            return preprocessors;
        }

        var previous = activeImport.Value;
        var invocation = new ManagedAssetImportInvocation(path);
        activeImport.Value = invocation;
        try
        {
            CreateImporter(registration.Factory).Import(new AssetImportContext(path, options));
        }
        catch (Exception ex) when (IsManagedExtensionException(ex))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"Managed importer '{registration.Descriptor.Id}' failed: {Unwrap(ex).Message}");
        }
        finally
        {
            activeImport.Value = previous;
        }

        var result = invocation.ToResult();
        if (!runPostprocessors)
        {
            return EditorHostResponse.Success(result);
        }

        var postprocessors = RunPostprocessorsForCommittedImport(result);
        return postprocessors.Error is not null
            ? postprocessors
            : EditorHostResponse.Success(result);
    }

    private EditorHostResponse RunPreprocessorsRoute(EditorHostRequest request) =>
        RunPreprocessors(RequiredString(request, "path"));

    private EditorHostResponse RunPostprocessorsRoute(EditorHostRequest request)
    {
        var asset = RequiredArgument<AssetInfo>(request, "asset");
        return RunPostprocessors(new[] { asset });
    }

    private EditorHostResponse RunPostprocessAllRoute(EditorHostRequest request)
    {
        var changes = RequiredArgument<IReadOnlyList<AssetChangeEvent>>(request, "changes");
        return RunPostprocessAll(changes);
    }

    private EditorHostResponse RunPreprocessors(string path)
    {
        var failures = new List<string>();
        foreach (var registration in postprocessorsByType.Values)
        {
            try
            {
                CreatePostprocessor(registration.Factory).OnPreprocessAsset(path);
            }
            catch (Exception ex) when (IsManagedExtensionException(ex))
            {
                failures.Add($"{registration.PostprocessorType.FullName}: {Unwrap(ex).Message}");
            }
        }

        return FailureOrSuccess("Managed asset preprocessors failed", failures);
    }

    private EditorHostResponse RunPostprocessors(IReadOnlyList<AssetInfo> assets)
    {
        var failures = new List<string>();
        foreach (var registration in postprocessorsByType.Values)
        {
            foreach (var asset in assets)
            {
                try
                {
                    CreatePostprocessor(registration.Factory).OnPostprocessAsset(asset);
                }
                catch (Exception ex) when (IsManagedExtensionException(ex))
                {
                    failures.Add($"{registration.PostprocessorType.FullName}: {Unwrap(ex).Message}");
                }
            }
        }

        return FailureOrSuccess("Managed asset postprocessors failed", failures);
    }

    private EditorHostResponse RunPostprocessAll(IReadOnlyList<AssetChangeEvent> changes)
    {
        var failures = new List<string>();
        foreach (var registration in postprocessorsByType.Values)
        {
            try
            {
                CreatePostprocessor(registration.Factory).OnPostprocessAllAssets(changes);
            }
            catch (Exception ex) when (IsManagedExtensionException(ex))
            {
                failures.Add($"{registration.PostprocessorType.FullName}: {Unwrap(ex).Message}");
            }
        }

        return FailureOrSuccess("Managed asset postprocessor batch failed", failures);
    }

    private EditorHostResponse CaptureDependency(EditorHostRequest request)
    {
        var invocation = RequiredActiveImport(request);
        invocation.Dependencies.Add(RequiredString(request, "path"));
        return EditorHostResponse.Success();
    }

    private EditorHostResponse CaptureOutput(EditorHostRequest request)
    {
        var invocation = RequiredActiveImport(request);
        invocation.Outputs.Add(RequiredArgument<ImportedAssetOutput>(request, "output"));
        return EditorHostResponse.Success();
    }

    private EditorHostResponse CaptureMetadata(EditorHostRequest request)
    {
        var invocation = RequiredActiveImport(request);
        invocation.Metadata[RequiredString(request, "key")] = RequiredString(request, "value");
        return EditorHostResponse.Success();
    }

    private ManagedAssetImportInvocation RequiredActiveImport(EditorHostRequest request)
    {
        var sourcePath = RequiredString(request, "sourcePath");
        var invocation = activeImport.Value;
        if (invocation is null || invocation.SourcePath != sourcePath)
        {
            throw new InvalidOperationException(
                $"No active managed import context exists for '{sourcePath}'.");
        }

        return invocation;
    }

    private ManagedImporterRegistration? ResolveImporter(string path, string? importerId)
    {
        if (!string.IsNullOrWhiteSpace(importerId))
        {
            return importersById.GetValueOrDefault(importerId);
        }

        var extension = Path.GetExtension(path).TrimStart('.');
        if (string.IsNullOrWhiteSpace(extension))
        {
            return null;
        }

        return importersById.Values.FirstOrDefault(registration =>
            registration.Descriptor.Extensions.Any(candidate =>
                string.Equals(candidate.TrimStart('.'), extension, StringComparison.OrdinalIgnoreCase)));
    }

    private static void ValidateImporterDescriptor(AssetImporterDescriptor descriptor, Type importerType)
    {
        if (string.IsNullOrWhiteSpace(descriptor.Id))
        {
            throw new ArgumentException($"Importer {importerType.FullName} returned an empty descriptor id.");
        }

        if (string.IsNullOrWhiteSpace(descriptor.DisplayName))
        {
            throw new ArgumentException(
                $"Importer {importerType.FullName} returned an empty descriptor display name.");
        }

        if (descriptor.Extensions.Count == 0
            || descriptor.Extensions.Any(string.IsNullOrWhiteSpace))
        {
            throw new ArgumentException(
                $"Importer {importerType.FullName} must declare at least one extension.");
        }

        if (descriptor.Version != AssetImporterDescriptor.VersionV1)
        {
            throw new ArgumentException(
                $"Importer {importerType.FullName} returned unsupported descriptor version "
                + $"{descriptor.Version}; expected V1.");
        }
    }

    private static EditorHostResponse FailureOrSuccess(string prefix, IReadOnlyList<string> failures) =>
        failures.Count == 0
            ? EditorHostResponse.Success()
            : EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"{prefix}: {string.Join("; ", failures)}");

    private static AssetInfo OutputToAssetInfo(ImportedAssetOutput output) =>
        new(
            output.Asset,
            Path.GetFileName(output.Path),
            output.Path,
            output.TypeName,
            Array.Empty<string>(),
            AssetState.Loaded);

    private static string RequiredString(EditorHostRequest request, string name) =>
        RequiredArgument<string>(request, name);

    private static T RequiredArgument<T>(EditorHostRequest request, string name)
    {
        if (!request.Arguments.TryGetValue(name, out var rawValue) || rawValue is not T value)
        {
            throw new ArgumentException(
                $"Route '{request.Api}' requires argument '{name}' of type {typeof(T).FullName}.");
        }

        return value;
    }

    private static AssetImporter CreateImporter(Delegate factory)
    {
        var value = InvokeFactory(factory);
        return value as AssetImporter
            ?? throw new InvalidOperationException(
                $"Importer factory returned {value?.GetType().FullName ?? "null"}.");
    }

    private static AssetPostprocessor CreatePostprocessor(Delegate factory)
    {
        var value = InvokeFactory(factory);
        return value as AssetPostprocessor
            ?? throw new InvalidOperationException(
                $"Postprocessor factory returned {value?.GetType().FullName ?? "null"}.");
    }

    private static object? InvokeFactory(Delegate factory)
    {
        try
        {
            return factory.DynamicInvoke();
        }
        catch (TargetInvocationException ex) when (ex.InnerException is not null)
        {
            throw ex.InnerException;
        }
    }

    private static bool IsManagedExtensionException(Exception ex) =>
        ex is not OutOfMemoryException;

    private static Exception Unwrap(Exception ex) =>
        ex is TargetInvocationException { InnerException: not null }
            ? ex.InnerException
            : ex;

    private sealed record ManagedImporterRegistration(
        Type ImporterType,
        AssetImporterDescriptor Descriptor,
        Delegate Factory);

    private sealed record ManagedPostprocessorRegistration(
        Type PostprocessorType,
        Delegate Factory);

    private sealed class ManagedAssetImportInvocation
    {
        public ManagedAssetImportInvocation(string sourcePath)
        {
            SourcePath = sourcePath;
        }

        public string SourcePath { get; }

        public List<string> Dependencies { get; } = new();

        public List<ImportedAssetOutput> Outputs { get; } = new();

        public Dictionary<string, string> Metadata { get; } = new(StringComparer.Ordinal);

        public ManagedAssetImportResult ToResult() =>
            new(SourcePath, Dependencies.ToArray(), Outputs.ToArray(), new Dictionary<string, string>(Metadata));
    }
}
