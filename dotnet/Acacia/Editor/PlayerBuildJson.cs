using System.Text.Json;
using Acacia.Editor.Build;

namespace Acacia.Editor;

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
        var role = build.GetProperty("role").GetString() == "server" ? RuntimeRole.Server : RuntimeRole.Client;
        return new BuildProfile(
            new BuildProfileId(role == RuntimeRole.Server ? $"{target}-{profile}-server" : $"{target}-{profile}"),
            build.GetProperty("label").GetString() ?? target,
            Target(target),
            release ? BuildConfiguration.Release : BuildConfiguration.Debug,
            role,
            OutputPath: build.GetProperty("outputPath").GetString() ?? string.Empty,
            StartupNodeAsset: build.GetProperty("startupNodeAsset").GetString() ?? string.Empty,
            Development: !release,
            Aot: aot.ValueKind == JsonValueKind.Null ? null : aot.GetBoolean()
        );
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
            ExecutablePath: null,
            TimeSpan.FromMilliseconds(report.GetProperty("durationMs").GetInt64()),
            Array.Empty<string>(),
            report.GetProperty("errors").EnumerateArray().Select(error => error.GetString() ?? string.Empty).ToArray()
        );
    }

    private static BuildTarget Target(string token) =>
        token switch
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
