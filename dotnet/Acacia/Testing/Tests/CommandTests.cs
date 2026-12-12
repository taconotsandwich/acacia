using System.Text.Json;
using System.Text.Json.Serialization;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed class CommandTests
{
    [Fact]
    public void EvidenceCommandsKeepOrderAndDrainExactlyOnce()
    {
        TestContext context = TestExecutionTests.Context();
        context.Observe("position", 42);
        context.Artifacts.AttachText("state.txt", "ready");
        context.Logs.Expect("started", 2);
        JsonElement[] commands = context.DrainCommands().ToArray();
        Assert.Equal(["observe", "attach_text", "expect_log"],
            commands.Select(command => command.GetProperty("op").GetString()));
        Assert.Equal(42, commands[0].GetProperty("value").GetInt32());
        Assert.Equal("ready", commands[1].GetProperty("text").GetString());
        Assert.Equal(2U, commands[2].GetProperty("count").GetUInt32());
        Assert.Empty(context.DrainCommands());
    }

    [Fact]
    public void StructuredValuesPreserveIntegerPrecisionAndNestedNulls()
    {
        TestContext context = TestExecutionTests.Context();
        context.Observe("state", new Dictionary<string, object?>
        {
            ["tick"] = ulong.MaxValue,
            ["values"] = new object?[] { true, null, 1.5 },
        });
        JsonElement value = Assert.Single(context.DrainCommands()).GetProperty("value");
        Assert.Equal(ulong.MaxValue, value.GetProperty("tick").GetUInt64());
        Assert.True(value.GetProperty("values")[0].GetBoolean());
        Assert.Equal(JsonValueKind.Null, value.GetProperty("values")[1].ValueKind);
        Assert.Equal(1.5, value.GetProperty("values")[2].GetDouble());
    }

    [Fact]
    public void NonFiniteNumbersCannotBeQueuedInACommand()
    {
        TestContext context = TestExecutionTests.Context();
        Assert.Throws<ArgumentException>(() => context.Observe("value", double.NaN));
        Assert.Throws<ArgumentException>(() => context.Observe("value", new object?[] { float.PositiveInfinity }));
        Assert.Empty(context.DrainCommands());
    }

    [Fact]
    public void CustomValuesUseAnExplicitGeneratedSerializationContract()
    {
        TestContext context = TestExecutionTests.Context();
        context.Observe("state", new CommandState("Counter", 2), CommandJsonContext.Default.CommandState);
        JsonElement value = Assert.Single(context.DrainCommands()).GetProperty("value");
        Assert.Equal("Counter", value.GetProperty("Name").GetString());
        Assert.Equal(2, value.GetProperty("Count").GetInt32());
    }

    [Fact]
    public void UnsupportedValuesCannotLeaveAPartiallyQueuedCommand()
    {
        TestContext context = TestExecutionTests.Context();
        Assert.Throws<ArgumentException>(() => context.Observe("opaque", new object()));
        Assert.Throws<ArgumentException>(() => context.Observe("keys", new Dictionary<int, string> { [1] = "value" }));
        Assert.Empty(context.DrainCommands());
    }

    [Fact]
    public void CanceledBodyCommandsAreRejectedWhileTeardownCanAttachEvidence()
    {
        using var cancellation = new CancellationTokenSource();
        var context = new TestContext(_ => throw new InvalidOperationException(), () => (0UL, 0UL), cancellation.Token);
        cancellation.Cancel();
        Assert.Throws<OperationCanceledException>(() => context.Artifacts.AttachText("body.txt", "late"));
        context.BeginTeardown();
        context.Artifacts.AttachText("cleanup.txt", "complete");
        Assert.Equal("cleanup.txt", Assert.Single(context.DrainCommands()).GetProperty("name").GetString());
    }

    [Fact]
    public async Task BackgroundThreadsCannotIssueRuntimeCommands()
    {
        TestContext context = TestExecutionTests.Context();
        await Task.Run(() => Assert.Throws<InvalidOperationException>(() => context.Observe("worker", true)));
        Assert.Empty(context.DrainCommands());
    }
}

public sealed record CommandState(string Name, int Count);

[JsonSerializable(typeof(CommandState))]
internal partial class CommandJsonContext : JsonSerializerContext;
