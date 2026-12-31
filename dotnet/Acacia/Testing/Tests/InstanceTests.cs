using System.Reflection;
using System.Text.Json;
using Xunit;

namespace Acacia.Testing.Tests;

[Collection("Engine event loop")]
public sealed class InstanceTests
{
    private const string Bound = "net.bound.quic";

    private static JsonElement Events(string json)
    {
        using JsonDocument document = JsonDocument.Parse(json);
        return document.RootElement.Clone();
    }

    private static string Published(string name, string key, string value) =>
        $$"""{"kind":"published","name":"{{name}}","key":"{{key}}","value":"{{value}}"}""";

    /// Runs `body` with what runs the continuations of one frame.
    private static void WithFrames(Action<Action> body)
    {
        Type scheduler = typeof(Engine.Acacia).Assembly.GetType("Acacia.Engine.ContinuationScheduler")!;
        Action tick = scheduler
            .GetMethod("Tick", BindingFlags.NonPublic | BindingFlags.Static)!
            .CreateDelegate<Action>();
        Action clear = scheduler
            .GetMethod("Clear", BindingFlags.NonPublic | BindingFlags.Static)!
            .CreateDelegate<Action>();
        clear();
        try
        {
            body(tick);
        }
        finally
        {
            clear();
        }
    }

    [Fact]
    public void ASpawnedInstanceIsAskedOfTheRunnerAndARunningNameIsRefused()
    {
        TestContext context = TestExecutionTests.Context();
        TestInstanceSpec spec = TestInstanceSpec.Server("server") with
        {
            LaunchValues = new Dictionary<string, string> { ["net.listen"] = "quic://127.0.0.1:0" },
        };
        TestInstance server = context.SpawnInstance(spec);
        Assert.Equal("server", server.Name);
        Assert.Equal(TestInstanceRole.Server, server.Role);
        Assert.Empty(server.Logs);

        JsonElement command = Assert.Single(context.DrainCommands());
        Assert.Equal("spawn_instance", command.GetProperty("op").GetString());
        JsonElement written = command.GetProperty("spec");
        Assert.Equal("server", written.GetProperty("name").GetString());
        Assert.Equal("server", written.GetProperty("role").GetString());
        Assert.Equal(JsonValueKind.Null, written.GetProperty("fixture").ValueKind);
        Assert.Equal("headless", written.GetProperty("presentation").GetString());
        Assert.Equal("quic://127.0.0.1:0", written.GetProperty("launch_values").GetProperty("net.listen").GetString());
        Assert.EndsWith("InstanceTests.cs", command.GetProperty("source").GetProperty("file").GetString());
        Assert.True(command.GetProperty("source").GetProperty("line").GetInt32() > 0);

        TestFailure refused = Assert.Throws<TestFailure>(() =>
            context.SpawnInstance(TestInstanceSpec.Client("server"))
        );
        Assert.Equal("The instance 'server' is running; stop it before another one takes its name.", refused.Message);
        Assert.Empty(context.DrainCommands());
        Assert.Equal(TestInstanceRole.Server, server.Role);
        Assert.False(context.TryGetInstance("client", out TestInstance? none));
        Assert.Null(none);
        Assert.True(context.TryGetInstance("server", out TestInstance? found));
        Assert.Equal("server", found!.Name);

        TestInstanceSpec windowed = TestInstanceSpec.Client("client") with
        {
            Fixture = "assets/worlds/arena.acacia",
            Presentation = TestPresentation.Windowed,
        };
        Assert.Equal(TestInstanceRole.Client, context.SpawnInstance(windowed).Role);
        written = Assert.Single(context.DrainCommands()).GetProperty("spec");
        Assert.Equal("client", written.GetProperty("role").GetString());
        Assert.Equal("assets/worlds/arena.acacia", written.GetProperty("fixture").GetString());
        Assert.Equal("windowed", written.GetProperty("presentation").GetString());
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            context.SpawnInstance(TestInstanceSpec.Client("other") with { Role = (TestInstanceRole)7 })
        );
        Assert.False(context.TryGetInstance("other", out _));
    }

    [Fact]
    public void AWaitAsksOnceAndEndsWithTheValueOnceItIsDelivered() =>
        WithFrames(tick =>
        {
            TestContext context = TestExecutionTests.Context();
            TestInstance server = context.SpawnInstance(TestInstanceSpec.Server("server"));
            _ = context.DrainCommands().ToArray();
            Assert.False(server.TryGetLaunchValue(Bound, out string? missing));
            Assert.Null(missing);

            Task<string> wait = server.WaitLaunchValue(Bound, TimeSpan.FromMilliseconds(1500));
            JsonElement command = Assert.Single(context.DrainCommands());
            Assert.Equal("await_launch_value", command.GetProperty("op").GetString());
            Assert.Equal("server", command.GetProperty("name").GetString());
            Assert.Equal(Bound, command.GetProperty("key").GetString());
            Assert.Equal(1500UL, command.GetProperty("timeout_ms").GetUInt64());
            Assert.EndsWith("InstanceTests.cs", command.GetProperty("source").GetProperty("file").GetString());

            tick();
            context.DeliverInstances(Events($"[{Published("server", "net.quic.pin", "abc")}]"));
            tick();
            Assert.False(wait.IsCompleted);
            context.DeliverInstances(
                Events(
                    $"[{Published("other", Bound, "quic://127.0.0.1:1")},"
                        + $"{Published("server", Bound, "quic://127.0.0.1:7777")}]"
                )
            );
            Assert.False(wait.IsCompleted);
            tick();
            Assert.True(wait.IsCompletedSuccessfully);
            Assert.Equal("quic://127.0.0.1:7777", wait.Result);
            Assert.True(server.TryGetLaunchValue("net.quic.pin", out string? pin));
            Assert.Equal("abc", pin);

            Task<string> again = server.WaitLaunchValue(Bound, TimeSpan.Zero);
            Assert.True(again.IsCompletedSuccessfully);
            Assert.Equal("quic://127.0.0.1:7777", again.Result);
            Assert.Empty(context.DrainCommands());
            Assert.Throws<AggregateException>(() =>
                server.WaitLaunchValue("late", TimeSpan.FromMilliseconds(-1)).Wait()
            );
            Assert.Empty(context.DrainCommands());
        });

    [Fact]
    public void AStoppedInstanceFreesItsNameAtOnceAndIsWaitedFor() =>
        WithFrames(tick =>
        {
            TestContext context = TestExecutionTests.Context();
            TestInstance client = context.SpawnInstance(TestInstanceSpec.Client("client"));
            context.DeliverInstances(Events($"[{Published("client", "duel.welcome", "1")}]"));
            _ = context.DrainCommands().ToArray();

            Task stop = client.Stop();
            JsonElement command = Assert.Single(context.DrainCommands());
            Assert.Equal("stop_instance", command.GetProperty("op").GetString());
            Assert.Equal("client", command.GetProperty("name").GetString());
            tick();
            Assert.False(stop.IsCompleted);

            TestInstance again = context.SpawnInstance(TestInstanceSpec.Server("client"));
            Assert.Equal(TestInstanceRole.Server, again.Role);
            Assert.False(again.TryGetLaunchValue("duel.welcome", out _));
            Assert.Single(context.DrainCommands());

            context.DeliverInstances(Events("""[{"kind":"stopped","name":"client"}]"""));
            Assert.False(stop.IsCompleted);
            tick();
            Assert.True(stop.IsCompletedSuccessfully);
            Assert.Throws<TestFailure>(() => context.SpawnInstance(TestInstanceSpec.Client("client")));

            Task first = again.Stop();
            Task second = again.Stop();
            Assert.True(second.IsCompletedSuccessfully);
            Assert.Single(context.DrainCommands());
            tick();
            Assert.False(first.IsCompleted);
            context.DeliverInstances(Events("""[{"kind":"stopped","name":"client"}]"""));
            tick();
            Assert.True(first.IsCompletedSuccessfully);
        });

    [Fact]
    public void AGameOfThePlanIsKnownOnceTheRunnerNamesItAndKeepsItsLines()
    {
        TestContext context = TestExecutionTests.Context();
        Assert.False(context.TryGetInstance("server", out _));
        context.DeliverInstances(
            Events(
                """
                [
                    {"kind":"line","name":"server","text":"too early to be kept"},
                    {"kind":"started","name":"server","role":"server"},
                    {"kind":"line","name":"server","text":"listening"},
                    {"kind":"published","name":"server","key":"net.bound.quic","value":"quic://127.0.0.1:9"},
                    {"kind":"started","name":"server","role":"client"},
                    {"kind":"started","name":"bot","role":"client"},
                    {"kind":"line","name":"server","text":"one joined"}
                ]
                """
            )
        );
        Assert.True(context.TryGetInstance("server", out TestInstance? server));
        Assert.Equal(TestInstanceRole.Server, server!.Role);
        Assert.Equal(["listening", "one joined"], server.Logs);
        Assert.True(server.TryGetLaunchValue(Bound, out string? bound));
        Assert.Equal("quic://127.0.0.1:9", bound);
        Assert.True(context.TryGetInstance("bot", out TestInstance? bot));
        Assert.Equal(TestInstanceRole.Client, bot!.Role);
        Assert.Throws<TestFailure>(() => context.SpawnInstance(TestInstanceSpec.Client("server")));
        Assert.Empty(context.DrainCommands());
        Assert.Throws<ArgumentException>(() =>
            context.DeliverInstances(Events("""[{"kind":"moved","name":"server"}]"""))
        );
    }

    [Fact]
    public void ATestRunsEightInstancesAtOneTimeUnlessItsOptionsSayOtherwise()
    {
        Assert.Equal(8, new TestOptions().MaxInstances);
        Assert.Equal(8, new AcaciaTestAttribute().MaxInstances);
        new TestOptions { MaxInstances = 0 }.Validate();
        Assert.Throws<ArgumentOutOfRangeException>(() => new TestOptions { MaxInstances = -1 }.Validate());
    }
}
