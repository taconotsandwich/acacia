using Acacia.Editor.Build;

namespace Acacia.Editor;

internal sealed class ManagedBuildProcessorRegistry
{
    private readonly Dictionary<Type, Delegate> processorsByType = new();

    public bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        try
        {
            response = request.Api switch
            {
                EditorRoutes.BUILD_BUILD_PIPELINE_REGISTER_PROCESSOR => RegisterProcessor(request),
                EditorRoutes.BUILD_BUILD_PIPELINE_GET_REGISTERED_PROCESSORS => EditorHostResponse.Success(GetProcessors()),
                EditorRoutes.BUILD_BUILD_PIPELINE_RUN_PREPROCESS_PROCESSORS =>
                    RunPreprocess(RequiredArgument<BuildProfile>(request, "profile")),
                EditorRoutes.BUILD_BUILD_PIPELINE_RUN_POSTPROCESS_PROCESSORS =>
                    RunPostprocess(RequiredArgument<BuildReport>(request, "report")),
                _ => EditorHostResponse.Success(),
            };
        }
        catch (ArgumentException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
            return true;
        }
        catch (InvalidOperationException ex)
        {
            response = EditorHostResponse.Failure(EditorHostErrorKind.HostFailure, ex.Message);
            return true;
        }

        return request.Api is EditorRoutes.BUILD_BUILD_PIPELINE_REGISTER_PROCESSOR
            or EditorRoutes.BUILD_BUILD_PIPELINE_GET_REGISTERED_PROCESSORS
            or EditorRoutes.BUILD_BUILD_PIPELINE_RUN_PREPROCESS_PROCESSORS
            or EditorRoutes.BUILD_BUILD_PIPELINE_RUN_POSTPROCESS_PROCESSORS;
    }

    private EditorHostResponse RegisterProcessor(EditorHostRequest request)
    {
        var processorType = RequiredArgument<Type>(request, "processorType");
        var factory = RequiredArgument<Delegate>(request, "factory");
        if (!typeof(BuildProcessor).IsAssignableFrom(processorType))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Build processor type '{processorType.FullName}' does not inherit BuildProcessor.");
        }

        CreateProcessor(factory, processorType);
        if (processorsByType.ContainsKey(processorType))
        {
            return EditorHostResponse.Failure(
                EditorHostErrorKind.InvalidArguments,
                $"Build processor type '{processorType.FullName}' is already registered.");
        }

        processorsByType[processorType] = factory;
        return EditorHostResponse.Success();
    }

    private IReadOnlyList<Type> GetProcessors() =>
        processorsByType.Keys
            .OrderBy(type => type.FullName, StringComparer.Ordinal)
            .ToArray();

    public EditorHostResponse RunPreprocess(BuildProfile profile)
    {
        var failures = new List<string>();
        foreach (var (processorType, factory) in processorsByType)
        {
            try
            {
                CreateProcessor(factory, processorType).OnPreprocessBuild(profile);
            }
            catch (Exception ex)
            {
                failures.Add($"{processorType.FullName}: {Unwrap(ex).Message}");
            }
        }

        return FailureOrSuccess("Managed build preprocessors failed", failures);
    }

    public EditorHostResponse RunPostprocess(BuildReport report)
    {
        var failures = new List<string>();
        foreach (var (processorType, factory) in processorsByType)
        {
            try
            {
                CreateProcessor(factory, processorType).OnPostprocessBuild(report);
            }
            catch (Exception ex)
            {
                failures.Add($"{processorType.FullName}: {Unwrap(ex).Message}");
            }
        }

        return FailureOrSuccess("Managed build postprocessors failed", failures);
    }

    private static BuildProcessor CreateProcessor(Delegate factory, Type processorType)
    {
        var value = factory.Method.Invoke(factory.Target, Array.Empty<object>());
        if (value is BuildProcessor processor)
        {
            return processor;
        }

        throw new InvalidOperationException(
            $"Build processor factory for '{processorType.FullName}' returned {value?.GetType().FullName ?? "null"}.");
    }

    private static EditorHostResponse FailureOrSuccess(string prefix, IReadOnlyList<string> failures) =>
        failures.Count == 0
            ? EditorHostResponse.Success()
            : EditorHostResponse.Failure(
                EditorHostErrorKind.HostFailure,
                $"{prefix}: {string.Join("; ", failures)}");

    private static Exception Unwrap(Exception ex)
    {
        while (ex is System.Reflection.TargetInvocationException { InnerException: not null })
        {
            ex = ex.InnerException;
        }

        return ex;
    }

    private static T RequiredArgument<T>(EditorHostRequest request, string name)
    {
        if (!request.Arguments.TryGetValue(name, out var value))
        {
            throw new ArgumentException($"Editor host route '{request.Api}' requires argument '{name}'.");
        }

        if (value is T typed)
        {
            return typed;
        }

        throw new ArgumentException(
            $"Editor host route '{request.Api}' expected argument '{name}' to be {typeof(T).FullName}.");
    }
}
