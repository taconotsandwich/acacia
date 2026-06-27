namespace Acacia.Editor.Build;

public readonly record struct BuildProfileId(string Value)
{
    public bool IsEmpty => string.IsNullOrWhiteSpace(Value);

    public static BuildProfileId Empty => default;

    public override string ToString() => Value ?? string.Empty;
}

public enum BuildTarget
{
    Windows,
    MacOS,
    Linux,
    SteamOS,
    Fedora,
    Ubuntu,
    Web,
    Ios,
    Android,
}

public enum BuildConfiguration
{
    Debug,
    Release,
}

public enum BuildResultKind
{
    Succeeded,
    Failed,
    Cancelled,
}

public sealed record BuildProfile(
    BuildProfileId Id,
    string Name,
    BuildTarget Target,
    BuildConfiguration Configuration,
    string OutputPath,
    string StartupNodeAsset,
    bool Development,
    bool Aot);

public sealed record BuildOptions
{
    public static BuildOptions Default { get; } = new();

    public bool Clean { get; init; }

    public bool RunAfterBuild { get; init; }

    public bool WaitForCompletion { get; init; } = true;
}

public sealed record BuildProgressEvent(
    BuildProfileId Profile,
    string Step,
    float Progress,
    string Message);

public sealed record BuildReport(
    BuildProfileId Profile,
    BuildResultKind Result,
    string OutputPath,
    TimeSpan Duration,
    IReadOnlyList<string> Warnings,
    IReadOnlyList<string> Errors);

public abstract class BuildProcessor
{
    public virtual void OnPreprocessBuild(BuildProfile profile)
    {
    }

    public virtual void OnPostprocessBuild(BuildReport report)
    {
    }
}

public static class BuildPipeline
{
    public static event Action<BuildProfile>? BuildStarted;
    public static event Action<BuildProgressEvent>? BuildProgress;
    public static event Action<BuildReport>? BuildFinished;

    public static IReadOnlyList<BuildProfile> GetProfiles() =>
        EditorApi.NotReady<IReadOnlyList<BuildProfile>>();

    public static BuildProfile GetActiveProfile() =>
        EditorApi.NotReady<BuildProfile>();

    public static void SetActiveProfile(BuildProfileId id) =>
        EditorApi.NotReady(EditorApi.Arg("id", id));

    public static BuildReport Build(BuildProfileId id, BuildOptions? options = null) =>
        EditorApi.NotReady<BuildReport>(
            EditorApi.Arg("id", id),
            EditorApi.Arg("options", options));

    public static BuildReport Build(BuildProfile profile, BuildOptions? options = null) =>
        EditorApi.NotReady<BuildReport>(
            EditorApi.Arg("profile", profile),
            EditorApi.Arg("options", options));

    public static BuildReport BuildAndRun(BuildProfileId id) =>
        EditorApi.NotReady<BuildReport>(EditorApi.Arg("id", id));

    public static void Clean(BuildProfileId id) =>
        EditorApi.NotReady(EditorApi.Arg("id", id));

    public static void RegisterProcessor<TProcessor>(Func<TProcessor> factory)
        where TProcessor : BuildProcessor =>
        EditorApi.NotReady(
            EditorApi.Arg("processorType", typeof(TProcessor)),
            EditorApi.Arg("factory", factory));

    public static IReadOnlyList<Type> GetRegisteredProcessors() =>
        EditorApi.NotReady<IReadOnlyList<Type>>();

    public static void RunPreprocessProcessors(BuildProfile profile) =>
        EditorApi.NotReady(EditorApi.Arg("profile", profile));

    public static void RunPostprocessProcessors(BuildReport report) =>
        EditorApi.NotReady(EditorApi.Arg("report", report));

    internal static void RaiseBuildStarted(BuildProfile profile) => BuildStarted?.Invoke(profile);

    internal static void RaiseBuildProgress(BuildProgressEvent progress) => BuildProgress?.Invoke(progress);

    internal static void RaiseBuildFinished(BuildReport report) => BuildFinished?.Invoke(report);
}
