using System.Text.Json;
using Xunit;

namespace Acacia.Weaver.Tests;

public sealed partial class WeaverTests
{
    [Theory]
    [InlineData(null)]
    [InlineData("0")]
    [InlineData("1")]
    public void IlVerify_policy_accepts_only_qualified_success(
        string? setting)
    {
        int probes = 0;
        IlVerifyInvocation? invocation = ResolveIlVerify(
            setting,
            "/repo",
            _ =>
            {
                probes++;
                return new IlVerifyProcessResult(
                    0,
                    IlVerifyPackageVersion + "-servicing.test",
                    string.Empty);
            });

        Assert.NotNull(invocation);
        Assert.Equal("/repo", invocation.WorkingDirectory);
        Assert.Equal(1, probes);
    }

    [Theory]
    [InlineData("")]
    [InlineData("true")]
    [InlineData("01")]
    [InlineData(" 1")]
    [InlineData("1 ")]
    public void IlVerify_policy_rejects_invalid_values_before_probe(
        string setting)
    {
        int probes = 0;

        InvalidOperationException error = Assert.Throws<InvalidOperationException>(
            () => ResolveIlVerify(
                setting,
                "/repo",
                _ =>
                {
                    probes++;
                    return new IlVerifyProcessResult(0, IlVerifyPackageVersion, "");
                }));

        Assert.Equal(0, probes);
        Assert.Contains(IlVerifyPolicyInvalid, error.Message);
    }

    [Theory]
    [InlineData(null)]
    [InlineData("0")]
    public void IlVerify_optional_policy_returns_null_when_tool_is_unavailable(
        string? setting)
    {
        Assert.Null(ResolveIlVerify(
            setting,
            "/repo",
            _ => new IlVerifyProcessResult(1, string.Empty, "tool missing")));
        Assert.Null(ResolveIlVerify(
            setting,
            null,
            _ => throw new InvalidOperationException("probe must not run")));
    }

    [Fact]
    public void IlVerify_required_policy_reports_missing_tool_and_manifest()
    {
        InvalidOperationException missingTool =
            Assert.Throws<InvalidOperationException>(
                () => ResolveIlVerify(
                    "1",
                    "/repo",
                    _ => new IlVerifyProcessResult(
                        1,
                        string.Empty,
                        "tool not restored")));
        Assert.Contains(IlVerifyRequiredUnavailable, missingTool.Message);
        Assert.Contains("tool not restored", missingTool.Message);

        InvalidOperationException missingManifest =
            Assert.Throws<InvalidOperationException>(
                () => ResolveIlVerify(
                    "1",
                    null,
                    _ => throw new InvalidOperationException("probe must not run")));
        Assert.Contains(IlVerifyRequiredUnavailable, missingManifest.Message);
        Assert.Contains("dotnet-tools.json", missingManifest.Message);
    }

    [Fact]
    public void IlVerify_result_parser_preserves_errors_and_rejects_tool_failure()
    {
        ISet<string> errors = ParseIlVerifyResult(
            new IlVerifyProcessResult(
                1,
                "Error [StackUnexpected] first\nError [StackUnexpected] second",
                "Error [UnresolvedToken] third"));
        Assert.Equal(
            ["StackUnexpected", "UnresolvedToken"],
            errors.Order(StringComparer.Ordinal));

        InvalidOperationException failure =
            Assert.Throws<InvalidOperationException>(
                () => ParseIlVerifyResult(
                    new IlVerifyProcessResult(
                        2,
                        string.Empty,
                        "unknown command-line option")));
        Assert.Contains(IlVerifyExecutionFailed, failure.Message);
        Assert.Contains("exited 2", failure.Message);

        Assert.Empty(ParseIlVerifyResult(
            new IlVerifyProcessResult(0, "All Classes and Methods Verified.", "")));
    }

    [Fact]
    public void IlVerify_manifest_pins_the_qualified_tool()
    {
        string workspace = FindIlVerifyWorkspace()
            ?? throw new InvalidOperationException("workspace manifest not found");
        string manifestPath = Path.Combine(
            workspace,
            ".config",
            "dotnet-tools.json");
        using JsonDocument manifest = JsonDocument.Parse(
            File.ReadAllText(manifestPath));
        JsonElement tool = manifest.RootElement
            .GetProperty("tools")
            .GetProperty("dotnet-ilverify");

        Assert.Equal(
            IlVerifyPackageVersion,
            tool.GetProperty("version").GetString());
        Assert.False(tool.GetProperty("rollForward").GetBoolean());
        Assert.Equal(
            ["ilverify"],
            tool.GetProperty("commands")
                .EnumerateArray()
                .Select(static command => command.GetString()
                    ?? throw new InvalidOperationException(
                        "tool command must be a string"))
                .ToArray());
    }
}
