using System.Text.Json;
using Acacia.Editor.Build;

namespace Acacia.Editor;

/// <summary>A build processor the generated declaration table lists.</summary>
internal sealed record EditorBuildProcessorEntry(Type ProcessorType, int Order, Func<BuildProcessor> Create);

/// <summary>
/// The <see cref="BuildProcessor"/> subclasses of the loaded editor code, in
/// the order they run: <c>[ExecutionOrder]</c>, then the order the generated
/// tables list them in, which is assembly reference order and then type full
/// name.
/// </summary>
internal sealed class ManagedBuildProcessors
{
    private readonly EditorBuildProcessorEntry[] processors;

    public ManagedBuildProcessors(IEnumerable<EditorBuildProcessorEntry> entries)
    {
        processors = entries.OrderBy(entry => entry.Order).ToArray();
    }

    public static ManagedBuildProcessors Empty { get; } = new(Array.Empty<EditorBuildProcessorEntry>());

    public IReadOnlyList<Type> Types => processors.Select(entry => entry.ProcessorType).ToArray();

    /// <summary>
    /// Run one stage the native editor sent: <c>preprocess</c> with the build,
    /// or <c>postprocess</c> with its report. Returns the failures.
    /// </summary>
    public IReadOnlyList<string> Run(string stageJson)
    {
        using var document = JsonDocument.Parse(stageJson);
        var root = document.RootElement;
        return root.GetProperty("stage").GetString() switch
        {
            "preprocess" => Preprocess(PlayerBuildJson.Profile(root.GetProperty("build"))) is { } failure
                ? new[] { failure }
                : Array.Empty<string>(),
            "postprocess" => Postprocess(PlayerBuildJson.Report(root)),
            var stage => throw new ArgumentException($"Unknown build processor stage '{stage}'."),
        };
    }

    /// <summary>
    /// Run each <see cref="BuildProcessor.OnPreprocessBuild"/> in order. The
    /// first one that throws stops the rest and fails the build; the result
    /// says which and why, and is null when all ran.
    /// </summary>
    public string? Preprocess(BuildProfile profile)
    {
        foreach (var entry in processors)
        {
            try
            {
                entry.Create().OnPreprocessBuild(profile);
            }
            catch (Exception error)
            {
                return $"Build preprocessor {entry.ProcessorType.FullName} failed: {error.Message}";
            }
        }

        return null;
    }

    /// <summary>
    /// Run every <see cref="BuildProcessor.OnPostprocessBuild"/> in order. The
    /// build is over, so one that throws does not stop the rest; the result
    /// lists the failures.
    /// </summary>
    public IReadOnlyList<string> Postprocess(BuildReport report)
    {
        var failures = new List<string>();
        foreach (var entry in processors)
        {
            try
            {
                entry.Create().OnPostprocessBuild(report);
            }
            catch (Exception error)
            {
                failures.Add($"Build postprocessor {entry.ProcessorType.FullName} failed: {error.Message}");
            }
        }

        return failures;
    }
}

/// <summary>
/// A player build as the native editor describes it: the target's token
/// (as <c>acacia build --target</c> takes it) and name, and the <c>dev</c> or
/// <c>release</c> profile; a report adds how it ended, how long it took and
/// its errors, output path, startup node and AOT choice.
/// </summary>
internal static class PlayerBuildJson
{
    public static BuildProfile Profile(JsonElement build)
    {
        var target = build.GetProperty("target").GetString() ?? string.Empty;
        var profile = build.GetProperty("profile").GetString() ?? string.Empty;
        var release = profile == "release";
        var aot = build.GetProperty("aot");
        return new BuildProfile(
            new BuildProfileId($"{target}-{profile}"),
            build.GetProperty("label").GetString() ?? target,
            Target(target),
            release ? BuildConfiguration.Release : BuildConfiguration.Debug,
            OutputPath: build.GetProperty("outputPath").GetString() ?? string.Empty,
            StartupNodeAsset: build.GetProperty("startupNodeAsset").GetString() ?? string.Empty,
            Development: !release,
            Aot: aot.ValueKind == JsonValueKind.Null ? null : aot.GetBoolean());
    }

    public static BuildReport Report(JsonElement report)
    {
        var profile = Profile(report.GetProperty("build"));
        var result = report.GetProperty("result").GetString() switch
        {
            "succeeded" => BuildResultKind.Succeeded,
            "failed" => BuildResultKind.Failed,
            "cancelled" => BuildResultKind.Cancelled,
            var other => throw new ArgumentException($"Unknown build result '{other}'."),
        };
        return new BuildReport(
            profile.Id,
            result,
            OutputPath: profile.OutputPath,
            TimeSpan.FromMilliseconds(report.GetProperty("durationMs").GetInt64()),
            Array.Empty<string>(),
            report.GetProperty("errors").EnumerateArray().Select(error => error.GetString() ?? string.Empty).ToArray());
    }

    private static BuildTarget Target(string token) => token switch
    {
        "windows" => BuildTarget.Windows,
        "macos" => BuildTarget.MacOS,
        "linux" => BuildTarget.Linux,
        "steamos" => BuildTarget.SteamOS,
        "fedora" => BuildTarget.Fedora,
        "ubuntu" => BuildTarget.Ubuntu,
        "web" => BuildTarget.Web,
        "ios" => BuildTarget.Ios,
        "ios-sim" => BuildTarget.IosSimulator,
        "android" => BuildTarget.Android,
        "bare" => BuildTarget.Bare,
        _ => throw new ArgumentException($"Unknown build target '{token}'."),
    };
}
