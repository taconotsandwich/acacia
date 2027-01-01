using System.Text.Json;
using Acacia.Editor.Build;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class ManagedBuildProcessorsTests
{
    private const string Build = """
        {
          "id": "ios-sim-release-server",
          "name": "iOS Simulator",
          "target": "IosSimulator",
          "configuration": "Release",
          "role": "server",
          "outputPath": "artifacts/player",
          "startupNodeAsset": "assets/scenes/start.acacia",
          "development": false,
          "aot": true
        }
        """;

    private const string DetailedReportJson = """
        {
          "profile": "ios-sim-release-server",
          "result": "Succeeded",
          "outputPath": "artifacts/player",
          "executablePath": "artifacts/player/game",
          "durationMs": 1500.0,
          "warnings": ["unused shader pass"],
          "errors": [],
          "stages": [
            {
              "stage": "compile_runtime",
              "component": "runtime",
              "action": "compile engine runtime",
              "durationMs": 950.5
            }
          ],
          "bundleSize": {
            "root": "artifacts/player",
            "exeBytes": 4096,
            "staticLibBytes": 256,
            "scriptsBytes": 2048,
            "dataBytes": 1024,
            "groups": [{ "name": "groups/default.group", "bytes": 512 }],
            "otherBytes": 128,
            "totalBytes": 7552
          }
        }
        """;

    private static readonly string StampName = typeof(StampProcessor).FullName!;
    private static readonly string RefuseName = typeof(RefuseProcessor).FullName!;
    private static readonly string ArchiveName = typeof(ArchiveProcessor).FullName!;

    [Theory]
    [InlineData("false")]
    [InlineData("true")]
    [InlineData("null")]
    public void Run_PreservesTheAotChoice(string aotJson)
    {
        var build = Build.Replace("\"aot\": true", $"\"aot\": {aotJson}");
        Assert.Empty(Processors().Run($$"""{"stage":"preprocess","build":{{build}},"processor":"{{StampName}}"}"""));
        var profile = Assert.IsType<BuildProfile>(StampProcessor.LastProfile);
        Assert.Equal(aotJson, JsonSerializer.Serialize(profile.Aot));
    }

    [Fact]
    public void Entries_AreSortedByExecutionOrder_AndSingleProcessorCallsFormatFailures()
    {
        var processors = Processors();
        Assert.Equal(
            new[] { typeof(StampProcessor), typeof(RefuseProcessor), typeof(ArchiveProcessor) },
            processors.Types
        );
        Assert.Equal(new[] { -5, 0, 10 }, processors.Entries.Select(entry => entry.Order).ToArray());

        Log.Clear();
        foreach (var entry in processors.Entries)
        {
            Assert.Null(processors.Preprocess(Profile("Shipping"), entry.ProcessorType.FullName!));
        }
        Assert.Equal(new[] { "stamp pre", "refuse pre", "archive pre" }, Log);

        Log.Clear();
        var failure = processors.Preprocess(Profile("Refused"), RefuseName);
        Assert.Equal($"Build preprocessor {RefuseName} failed: no signing key", failure);
        Assert.Equal(new[] { "refuse pre" }, Log);

        Log.Clear();
        var postFailures = processors.Postprocess(Report(BuildResultKind.Failed), RefuseName);
        Assert.Equal(new[] { $"Build postprocessor {RefuseName} failed: the build failed" }, postFailures);
        Assert.Equal(new[] { "refuse post" }, Log);
    }

    [Fact]
    public void Run_ReadsTheStageTheEditorSent()
    {
        var processors = Processors();
        Log.Clear();

        foreach (var name in new[] { StampName, RefuseName, ArchiveName })
        {
            Assert.Empty(processors.Run($$"""{"stage":"preprocess","build":{{Build}},"processor":"{{name}}"}"""));
        }
        foreach (var name in new[] { StampName, RefuseName, ArchiveName })
        {
            Assert.Empty(
                processors.Run($$"""{"stage":"postprocess","report":{{DetailedReportJson}},"processor":"{{name}}"}""")
            );
        }
        var failedReportJson = """
            {
              "profile": "ios-sim-release-server",
              "result": "Failed",
              "outputPath": "artifacts/player",
              "durationMs": 20.0,
              "warnings": [],
              "errors": ["link failed"]
            }
            """;
        var failures = new List<string>();
        foreach (var name in new[] { StampName, RefuseName, ArchiveName })
        {
            failures.AddRange(
                processors.Run($$"""{"stage":"postprocess","report":{{failedReportJson}},"processor":"{{name}}"}""")
            );
        }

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
        Assert.Equal(BuildTarget.IOSSimulator, profile.Target);
        Assert.Equal(BuildConfiguration.Release, profile.Configuration);
        Assert.False(profile.Development);
        Assert.Equal("artifacts/player", profile.OutputPath);
        Assert.Equal("assets/scenes/start.acacia", profile.StartupNodeAsset);
        Assert.True(profile.Aot);
        var report = Assert.IsType<BuildReport>(StampProcessor.LastReport);
        Assert.Equal(profile.Id, report.Profile);
        Assert.Equal(profile.OutputPath, report.OutputPath);
        Assert.Null(report.ExecutablePath);
        Assert.Equal(BuildResultKind.Failed, report.Result);
        Assert.Equal(TimeSpan.FromMilliseconds(20), report.Duration);
        Assert.Empty(report.Warnings);
        Assert.Equal(new[] { "link failed" }, report.Errors);
        Assert.Empty(report.Stages);
        Assert.Null(report.BundleSize);
    }

    [Fact]
    public void WireCodec_And_PostprocessBuild_DecodeTheSameReportJsonIdentically()
    {
        var processors = Processors();
        Assert.Empty(
            processors.Run($$"""{"stage":"postprocess","report":{{DetailedReportJson}},"processor":"{{StampName}}"}""")
        );
        var processorReport = Assert.IsType<BuildReport>(StampProcessor.LastReport);

        var wireReport = NativeEditorHostWire.BuildReportValue(
            JsonSerializer.Deserialize<EditorHostWireValue>(DetailedReportJson)!
        );

        BuildReport? eventReport = null;
        var events = new ManagedEditorEventHost();
        events.Subscribe(EditorEventKind.BuildFinished, (Action<BuildReport>)(report => eventReport = report));
        events.Raise($$"""{"kind":"buildFinished","report":{{DetailedReportJson}}}""");

        foreach (var report in new[] { processorReport, wireReport, Assert.IsType<BuildReport>(eventReport) })
        {
            Assert.Equal(new BuildProfileId("ios-sim-release-server"), report.Profile);
            Assert.Equal(BuildResultKind.Succeeded, report.Result);
            Assert.Equal("artifacts/player", report.OutputPath);
            Assert.Equal("artifacts/player/game", report.ExecutablePath);
            Assert.Equal(TimeSpan.FromMilliseconds(1500), report.Duration);
            Assert.Equal(new[] { "unused shader pass" }, report.Warnings);
            Assert.Empty(report.Errors);
            var stage = Assert.Single(report.Stages);
            Assert.Equal("compile_runtime", stage.Stage);
            Assert.Equal("runtime", stage.Component);
            Assert.Equal("compile engine runtime", stage.Action);
            Assert.Equal(TimeSpan.FromMilliseconds(950.5), stage.Duration);
            var size = Assert.IsType<BundleSizeSummary>(report.BundleSize);
            Assert.Equal("artifacts/player", size.Root);
            Assert.Equal(4096L, size.ExeBytes);
            Assert.Equal(256L, size.StaticLibBytes);
            Assert.Equal(2048L, size.ScriptsBytes);
            Assert.Equal(1024L, size.DataBytes);
            var group = Assert.Single(size.Groups);
            Assert.Equal("groups/default.group", group.Name);
            Assert.Equal(512L, group.Bytes);
            Assert.Equal(128L, size.OtherBytes);
            Assert.Equal(7552L, size.TotalBytes);
        }
    }

    [Fact]
    public void Run_RejectsUnknownStage_AndRequiresValidProcessorSelector()
    {
        var processors = Processors();
        Assert.Throws<ArgumentException>(() =>
            processors.Run($$"""{"stage":"package","processor":"{{ArchiveName}}"}""")
        );

        foreach (
            var bad in new[]
            {
                $$"""{"stage":"preprocess","build":{{Build}}}""",
                $$"""{"stage":"preprocess","build":{{Build}},"processor":null}""",
                $$"""{"stage":"preprocess","build":{{Build}},"processor":42}""",
                $$"""{"stage":"preprocess","build":{{Build}},"processor":"   "}""",
            }
        )
        {
            Assert.Throws<ArgumentException>(() => processors.Run(bad));
        }

        Log.Clear();
        Assert.Empty(processors.Run($$"""{"stage":"preprocess","build":{{Build}},"processor":"{{ArchiveName}}"}"""));
        Assert.Empty(
            processors.Run(
                $$"""{"stage":"postprocess","report":{{DetailedReportJson}},"processor":"{{ArchiveName}}"}"""
            )
        );
        Assert.Equal(new[] { "archive pre", "archive post" }, Log);

        var missing = processors.Run($$"""{"stage":"preprocess","build":{{Build}},"processor":"Missing.Processor"}""");
        Assert.Single(missing);
        Assert.Contains("Missing.Processor", missing[0]);
    }

    [Fact]
    public void PlayerBuildJson_ReadsHostProfileIdVerbatim_AndRejectsInvalidValues()
    {
        using var customId = JsonDocument.Parse(
            Build.Replace("\"id\": \"ios-sim-release-server\"", "\"id\": \"host-custom-id\"")
        );
        Assert.Equal(new BuildProfileId("host-custom-id"), PlayerBuildJson.Profile(customId.RootElement).Id);

        foreach (
            var badProfile in new[]
            {
                Build.Replace("\"target\": \"IosSimulator\"", "\"target\": \"Mars\""),
                Build.Replace("\"configuration\": \"Release\"", "\"configuration\": \"Shipping\""),
                Build.Replace("\"role\": \"server\"", "\"role\": \"spectator\""),
                Build.Replace("\"role\": \"server\"", "\"role\": null"),
            }
        )
        {
            using var doc = JsonDocument.Parse(badProfile);
            Assert.ThrowsAny<Exception>(() => PlayerBuildJson.Profile(doc.RootElement));
        }

        foreach (
            var badReport in new[]
            {
                DetailedReportJson.Replace("\"result\": \"Succeeded\"", "\"result\": \"Pending\""),
                DetailedReportJson.Replace("\"durationMs\": 1500.0", "\"durationMs\": -1.0"),
                DetailedReportJson.Replace("\"durationMs\": 950.5", "\"durationMs\": -0.5"),
            }
        )
        {
            using var doc = JsonDocument.Parse(badReport);
            Assert.ThrowsAny<Exception>(() => PlayerBuildJson.Report(doc.RootElement));
        }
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
            Array.Empty<string>(),
            Array.Empty<BuildStageTiming>(),
            BundleSize: null
        );

    private static readonly List<string> Log = new();

    internal sealed class StampProcessor : BuildProcessor
    {
        public static BuildProfile? LastProfile { get; private set; }

        public static BuildReport? LastReport { get; private set; }

        protected override void OnPreprocessBuild(BuildProfile profile)
        {
            LastProfile = profile;
            Log.Add("stamp pre");
        }

        protected override void OnPostprocessBuild(BuildReport report)
        {
            LastReport = report;
            Log.Add("stamp post");
        }
    }

    internal sealed class RefuseProcessor : BuildProcessor
    {
        protected override void OnPreprocessBuild(BuildProfile profile)
        {
            Log.Add("refuse pre");
            if (profile.Name == "Refused")
                throw new InvalidOperationException("no signing key");
        }

        protected override void OnPostprocessBuild(BuildReport report)
        {
            Log.Add("refuse post");
            if (report.Result == BuildResultKind.Failed)
                throw new InvalidOperationException("the build failed");
        }
    }

    internal sealed class ArchiveProcessor : BuildProcessor
    {
        protected override void OnPreprocessBuild(BuildProfile profile) => Log.Add("archive pre");

        protected override void OnPostprocessBuild(BuildReport report) => Log.Add("archive post");
    }
}
