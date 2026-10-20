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
    IosSimulator,
    Bare,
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
    bool? Aot);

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

/// <summary>
/// Runs around every player build the editor makes. The editor finds each
/// subclass in the loaded editor code by its base class and creates it with
/// its parameterless constructor for each call. Processors run in
/// <c>[ExecutionOrder]</c> order, lowest first; equal ones in assembly reference
/// order, then by type full name.
/// </summary>
public abstract class BuildProcessor
{
    /// <summary>Before the player build starts. A throw fails the build, which then does not run.</summary>
    public virtual void OnPreprocessBuild(BuildProfile profile)
    {
    }

    /// <summary>After the player build finished, with its report, whether it succeeded or not.</summary>
    public virtual void OnPostprocessBuild(BuildReport report)
    {
    }
}

public static class BuildPipeline
{
    public static IReadOnlyList<BuildProfile> GetProfiles() =>
        EditorApi.Invoke<IReadOnlyList<BuildProfile>>(EditorRoutes.BUILD_BUILD_PIPELINE_GET_PROFILES);

    public static BuildProfile GetActiveProfile() =>
        EditorApi.Invoke<BuildProfile>(EditorRoutes.BUILD_BUILD_PIPELINE_GET_ACTIVE_PROFILE);

    public static void SetActiveProfile(BuildProfileId id) =>
        EditorApi.Invoke(EditorRoutes.BUILD_BUILD_PIPELINE_SET_ACTIVE_PROFILE, EditorApi.Arg("id", id));

    public static BuildReport Build(BuildProfileId id, BuildOptions? options = null) =>
        EditorApi.Invoke<BuildReport>(
            EditorRoutes.BUILD_BUILD_PIPELINE_BUILD,
            EditorApi.Arg("id", id),
            EditorApi.Arg("options", options));

    public static BuildReport Build(BuildProfile profile, BuildOptions? options = null) =>
        EditorApi.Invoke<BuildReport>(
            EditorRoutes.BUILD_BUILD_PIPELINE_BUILD,
            EditorApi.Arg("profile", profile),
            EditorApi.Arg("options", options));

    public static BuildReport BuildAndRun(BuildProfileId id) =>
        EditorApi.Invoke<BuildReport>(EditorRoutes.BUILD_BUILD_PIPELINE_BUILD_AND_RUN, EditorApi.Arg("id", id));

    public static void Clean(BuildProfileId id) =>
        EditorApi.Invoke(EditorRoutes.BUILD_BUILD_PIPELINE_CLEAN, EditorApi.Arg("id", id));
}
