using System.Text.Json;
using Acacia.Editor.Build;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class ManagedBuildProcessorsTests
{
    private const string Build =
        """{"target":"ios-sim","label":"iOS Simulator","profile":"re"""
        + """lease","role":"server","outputPath":"artifacts/player","startup"""
        + """NodeAsset":"assets/scenes/start.acacia","aot":true}""";

    [Theory]
    [InlineData("false")]
    [InlineData("true")]
    [InlineData("null")]
    public void Run_PreservesTheAotChoice(string aotJson)
    {
        var build = Build.Replace("\"aot\":true", $"\"aot\":{aotJson}");
        Assert.Empty(Processors().Run($$"""{"stage":"preprocess","build":{{build}}}"""));
        var profile = Assert.IsType<BuildProfile>(StampProcessor.LastProfile);
        Assert.Equal(aotJson, JsonSerializer.Serialize(profile.Aot));
    }

    [Fact]
    public void Preprocessors_RunInOrder_AndTheFirstThrowStopsTheRest()
    {
        var processors = Processors();
        Log.Clear();

        Assert.Null(processors.Preprocess(Profile("Shipping")));
        Assert.Equal(new[] { "stamp pre", "refuse pre", "archive pre" }, Log);

        Log.Clear();
        var failure = processors.Preprocess(Profile("Refused"));
        Assert.Equal($"Build preprocessor {typeof(RefuseProcessor).FullName} failed: no signing key", failure);
        Assert.Equal(new[] { "stamp pre", "refuse pre" }, Log);
    }

    [Fact]
    public void Postprocessors_AllRun_AndListEachFailure()
    {
        var processors = Processors();
        Log.Clear();

        var failures = processors.Postprocess(Report(BuildResultKind.Failed));

        Assert.Equal(
            new[] { $"Build postprocessor {typeof(RefuseProcessor).FullName} failed: the build failed" },
            failures
        );
        Assert.Equal(new[] { "stamp post", "refuse post", "archive post" }, Log);
    }

    [Fact]
    public void Run_ReadsTheStageTheEditorSent()
    {
        var processors = Processors();
        Log.Clear();

        Assert.Empty(processors.Run($$"""{"stage":"preprocess","build":{{Build}}}"""));
        Assert.Empty(
            processors.Run(
                $$"""{"stage":"postprocess","build":{{Build}},"result":"succeeded","durationMs":1500,"errors":[]}"""
            )
        );
        var failures = processors.Run(
            $$"""{"stage":"postprocess","build":{{Build}},"result":"failed","durationMs":20,"errors":["link failed"]}"""
        );

        Assert.Single(failures);
        Assert.Equal(
            new[]
            {
                "stamp pre",
                "refuse pre",
                "archive pre",
                "stamp post",
                "refuse post",
                "archive post",
                "stamp post",
                "refuse post",
                "archive post",
            },
            Log
        );
        var profile = Assert.IsType<BuildProfile>(StampProcessor.LastProfile);
        Assert.Equal(new BuildProfileId("ios-sim-release-server"), profile.Id);
        Assert.Equal(RuntimeRole.Server, profile.Role);
        Assert.Equal("iOS Simulator", profile.Name);
        Assert.Equal(BuildTarget.IosSimulator, profile.Target);
        Assert.Equal(BuildConfiguration.Release, profile.Configuration);
        Assert.False(profile.Development);
        Assert.Equal("artifacts/player", profile.OutputPath);
        Assert.Equal("assets/scenes/start.acacia", profile.StartupNodeAsset);
        Assert.True(profile.Aot);
        var report = Assert.IsType<BuildReport>(StampProcessor.LastReport);
        Assert.Equal(profile.Id, report.Profile);
        Assert.Equal(profile.OutputPath, report.OutputPath);
        Assert.Equal(BuildResultKind.Failed, report.Result);
        Assert.Equal(TimeSpan.FromMilliseconds(20), report.Duration);
        Assert.Equal(new[] { "link failed" }, report.Errors);
    }

    [Fact]
    public void Run_RejectsAnUnknownStage()
    {
        Assert.Throws<ArgumentException>(() => Processors().Run("""{"stage":"package"}"""));
    }

    // Listed out of order: the order, not the listing, decides.
    private static ManagedBuildProcessors Processors() =>
        new(
            new[]
            {
                new EditorBuildProcessorEntry(typeof(ArchiveProcessor), 10, () => new ArchiveProcessor()),
                new EditorBuildProcessorEntry(typeof(StampProcessor), -5, () => new StampProcessor()),
                new EditorBuildProcessorEntry(typeof(RefuseProcessor), 0, () => new RefuseProcessor()),
            }
        );

    private static BuildProfile Profile(string name) =>
        new(
            new BuildProfileId("macos-dev"),
            name,
            BuildTarget.MacOS,
            BuildConfiguration.Debug,
            RuntimeRole.Client,
            OutputPath: string.Empty,
            StartupNodeAsset: string.Empty,
            Development: true,
            Aot: false
        );

    private static BuildReport Report(BuildResultKind result) =>
        new(
            new BuildProfileId("macos-dev"),
            result,
            OutputPath: string.Empty,
            ExecutablePath: null,
            TimeSpan.FromSeconds(1),
            Array.Empty<string>(),
            Array.Empty<string>()
        );

    private static readonly List<string> Log = new();

    internal sealed class StampProcessor : BuildProcessor
    {
        public static BuildProfile? LastProfile { get; private set; }

        public static BuildReport? LastReport { get; private set; }

        public override void OnPreprocessBuild(BuildProfile profile)
        {
            LastProfile = profile;
            Log.Add("stamp pre");
        }

        public override void OnPostprocessBuild(BuildReport report)
        {
            LastReport = report;
            Log.Add("stamp post");
        }
    }

    internal sealed class RefuseProcessor : BuildProcessor
    {
        public override void OnPreprocessBuild(BuildProfile profile)
        {
            Log.Add("refuse pre");
            if (profile.Name == "Refused")
                throw new InvalidOperationException("no signing key");
        }

        public override void OnPostprocessBuild(BuildReport report)
        {
            Log.Add("refuse post");
            if (report.Result == BuildResultKind.Failed)
                throw new InvalidOperationException("the build failed");
        }
    }

    internal sealed class ArchiveProcessor : BuildProcessor
    {
        public override void OnPreprocessBuild(BuildProfile profile) => Log.Add("archive pre");

        public override void OnPostprocessBuild(BuildReport report) => Log.Add("archive post");
    }
}
