using System.Text.Json;
using Acacia.Editor.Agentic;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class AgenticToolTests
{
    [AgenticTool("tests.echo", Description = "Echo a typed argument", Kind = AgenticToolKind.Query)]
    internal static string Echo(string value) => value;

    [AgenticTool("tests.fail")]
    internal static void Fail() => throw new AgenticToolException("expected_failure", "Fixture failure");

    internal sealed record Item(string Name, int Count);

    [AgenticTool("tests.items", Kind = AgenticToolKind.Query)]
    internal static List<Item> Items(List<Item> items) => items;

    [Fact]
    public void Generated_declarations_dispatch_and_retire_with_session()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(AgenticToolTests).Assembly.Location,
        ]);
        var declared = Assert.Single(session.Declarations.AgenticTools, entry => entry.Name == "tests.echo");
        Assert.Equal("query", declared.Kind);
        var descriptors = session.Agentic.List();
        var descriptor = Assert.Single(descriptors, entry => entry.Name == "tests.echo");
        Assert.Equal("object", descriptor.InputSchema["type"]!.GetValue<string>());
        Assert.False(descriptor.InputSchema["additionalProperties"]!.GetValue<bool>());
        Assert.Equal("string", descriptor.OutputSchema["type"]!.GetValue<string>());
        JsonElement Run(string name, string args) =>
            Call(session, "routeStart", "test", name, args).GetProperty("outcome");
        Assert.Equal("hello", Run("tests.echo", "{\"value\":\"hello\"}").GetProperty("value").GetString());
        Assert.Equal("invalid_arguments", Run("tests.echo", "{}").GetProperty("error").GetProperty("code").GetString());
        Assert.Equal(
            "invalid_arguments",
            Run("tests.echo", "{\"value\":null}").GetProperty("error").GetProperty("code").GetString()
        );
        Assert.Equal("expected_failure", Run("tests.fail", "{}").GetProperty("error").GetProperty("code").GetString());
        var result = Run("tests.items", "{\"items\":[{\"name\":\"kept\",\"count\":3}]}");
        Assert.True(result.TryGetProperty("value", out var items), result.ToString());
        Assert.Equal("kept", items[0].GetProperty("name").GetString());
        Assert.Equal(3, items[0].GetProperty("count").GetInt32());
        session.Dispose();
        Assert.Empty(session.Agentic.List());
        Assert.Throws<ObjectDisposedException>(() => Run("tests.echo", "{\"value\":\"late\"}"));
    }

    [AgenticTool("tests.async")]
    internal static async Task<int> Async(CancellationToken cancellation, int value)
    {
        var thread = Environment.CurrentManagedThreadId;
        await Task.Delay(20, cancellation);
        Assert.Equal(thread, Environment.CurrentManagedThreadId);
        return value;
    }

    [AgenticTool("tests.valueTask")]
    internal static async ValueTask<string> ValueTaskTool(string value)
    {
        await Task.Yield();
        return value;
    }

    [AgenticTool("tests.cancel")]
    internal static async ValueTask Cancel(CancellationToken cancellation) =>
        await Task.Delay(Timeout.Infinite, cancellation);

    [AgenticTool("tests.external")]
    internal static async Task External(string key) => await (Task)AppDomain.CurrentDomain.GetData(key)!;

    [AgenticTool("tests.stubborn")]
    internal static async Task Stubborn(string key)
    {
        await (Task)AppDomain.CurrentDomain.GetData(key)!;
        AppDomain.CurrentDomain.SetData(key, "continued");
    }

    [AgenticTool("tests.offThread")]
    internal static async Task OffThread() => await Task.Run(Acacia.Editor.Diagnostics.EditorConsole.Clear);

    [AgenticTool("tests.asyncDto")]
    internal static async Task<Item> AsyncDto()
    {
        await Task.Yield();
        return new("unloaded", 1);
    }

    internal static JsonElement Call(
        EditorPluginBootstrap.EditorPluginStartupSession session,
        string operation,
        string id,
        string name = "",
        string args = "{}"
    ) =>
        JsonSerializer.SerializeToElement(
            session.InvokeAgentic(
                JsonSerializer.Serialize(
                    new
                    {
                        operation,
                        arguments = new
                        {
                            id,
                            call = new { operation = name, args = JsonSerializer.Deserialize<JsonElement>(args) },
                        },
                    }
                )
            )
        );

    internal static JsonElement Wait(
        EditorPluginBootstrap.EditorPluginStartupSession session,
        string id,
        JsonElement result
    )
    {
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (result.GetProperty("status").GetString() == "pending" && DateTime.UtcNow < deadline)
        {
            Thread.Sleep(1);
            result = Call(session, "routePoll", id);
        }
        Assert.Equal("complete", result.GetProperty("status").GetString());
        return result.GetProperty("outcome");
    }

    [Fact]
    public void Async_results_schemas_and_cancellation_share_the_session_runner()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(AgenticToolTests).Assembly.Location,
        ]);
        var descriptor = Assert.Single(session.Agentic.List(), entry => entry.Name == "tests.async");
        Assert.Null(descriptor.InputSchema["properties"]!["cancellation"]);
        Assert.Equal("integer", descriptor.OutputSchema["type"]!.GetValue<string>());
        var key = Guid.NewGuid().ToString();
        var gate = new TaskCompletionSource();
        AppDomain.CurrentDomain.SetData(key, gate.Task);
        try
        {
            var gated = Call(session, "routeStart", "gated", "tests.external", JsonSerializer.Serialize(new { key }));
            Assert.Equal("pending", gated.GetProperty("status").GetString());
            gate.SetResult();
            Wait(session, "gated", gated);
        }
        finally
        {
            gate.TrySetResult();
            AppDomain.CurrentDomain.SetData(key, null);
        }
        var result = Call(session, "routeStart", "async", "tests.async", "{\"value\":42}");
        Assert.Equal(42, Wait(session, "async", result).GetProperty("value").GetInt32());
        result = Call(session, "routeStart", "value", "tests.valueTask", "{\"value\":\"kept\"}");
        Assert.Equal("kept", Wait(session, "value", result).GetProperty("value").GetString());
        result = Call(session, "routeStart", "cancel", "tests.cancel");
        Assert.Equal("pending", result.GetProperty("status").GetString());
        result = Call(session, "routeCancel", "cancel");
        Assert.Equal("cancelled", Wait(session, "cancel", result).GetProperty("error").GetProperty("code").GetString());
        result = Call(session, "routeStart", "offThread", "tests.offThread");
        Assert.Contains(
            "owning thread",
            Wait(session, "offThread", result).GetProperty("error").GetProperty("message").GetString()
        );
    }

    [Fact]
    public void Retirement_preserves_the_session_until_an_uncooperative_task_settles()
    {
        var key = Guid.NewGuid().ToString();
        var gate = new TaskCompletionSource();
        AppDomain.CurrentDomain.SetData(key, gate.Task);
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(AgenticToolTests).Assembly.Location,
        ]);
        try
        {
            var result = Call(
                session,
                "routeStart",
                "external",
                "tests.external",
                JsonSerializer.Serialize(new { key })
            );
            Assert.Equal("pending", result.GetProperty("status").GetString());
            Assert.Throws<InvalidOperationException>(() => session.Dispose());
            Assert.NotEmpty(session.Agentic.List());
            gate.SetResult();
            Wait(session, "external", result);
            session.Dispose();
            Assert.Empty(session.Agentic.List());
        }
        finally
        {
            gate.TrySetResult();
            AppDomain.CurrentDomain.SetData(key, null);
        }
    }

    [Fact]
    public void Abandoning_forgets_an_uncooperative_task_and_never_continues_it()
    {
        var key = Guid.NewGuid().ToString();
        var gate = new TaskCompletionSource();
        AppDomain.CurrentDomain.SetData(key, gate.Task);
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(AgenticToolTests).Assembly.Location,
        ]);
        try
        {
            var args = JsonSerializer.Serialize(new { key });
            Assert.Equal(
                "pending",
                Call(session, "routeStart", "job", "tests.stubborn", args).GetProperty("status").GetString()
            );
            Assert.Equal("pending", Call(session, "routeCancel", "job").GetProperty("status").GetString());
            var abandoned = Call(session, "routeAbandon", "job");
            Assert.Equal("complete", abandoned.GetProperty("status").GetString());
            Assert.Equal(
                "abandoned",
                abandoned.GetProperty("outcome").GetProperty("error").GetProperty("code").GetString()
            );
            Assert.Throws<InvalidOperationException>(() => Call(session, "routePoll", "job"));

            gate.SetResult();
            // Another invocation pumping its own work runs nothing of the abandoned one.
            Wait(session, "other", Call(session, "routeStart", "other", "tests.async", "{\"value\":1}"));
            Assert.Same(gate.Task, AppDomain.CurrentDomain.GetData(key));

            session.Dispose();
            Assert.Empty(session.Agentic.List());
        }
        finally
        {
            gate.TrySetResult();
            AppDomain.CurrentDomain.SetData(key, null);
        }
    }

    [Fact]
    public async Task Executed_async_tools_release_their_collectible_code_and_result_types()
    {
        var unloaded = ExecuteAndRetire();
        var warnings = new List<string>();
        await EditorCodeUnloadWatch.Watch(unloaded, warnings.Add);
        Assert.Empty(warnings);
        Assert.False(unloaded.IsAlive);
    }

    [AgenticTool("fixture.echo", Description = "Echo a value.", Kind = AgenticToolKind.Query)]
    internal static string FixtureEcho(string value) => value;

    private static string ContractFixture([System.Runtime.CompilerServices.CallerFilePath] string source = "") =>
        Path.GetFullPath(
            Path.Combine(
                Path.GetDirectoryName(source)!,
                "../../../../crates/acacia-scripting-tools/tests/fixtures/provider_messages.json"
            )
        );

    // The Rust side reads these same messages, in acacia-scripting-tools.
    [Fact]
    public void Managed_tools_read_and_answer_the_shared_contract_messages()
    {
        using var fixture = JsonDocument.Parse(File.ReadAllText(ContractFixture()));
        var requests = fixture.RootElement.GetProperty("requests");
        var invocations = fixture.RootElement.GetProperty("invocations");
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(AgenticToolTests).Assembly.Location,
        ]);
        JsonElement Send(JsonElement request) =>
            JsonSerializer.SerializeToElement(session.InvokeAgentic(request.GetRawText()));

        var expected = fixture.RootElement.GetProperty("descriptors")[0];
        var listed = (AgenticDescriptor[])session.InvokeAgentic(requests[0].GetRawText());
        var descriptor = Assert.Single(listed, entry => entry.Name == expected.GetProperty("name").GetString());
        Assert.Equal(expected.GetProperty("description").GetString(), descriptor.Description);
        Assert.Equal(expected.GetProperty("scope").GetString(), descriptor.Scope);
        Assert.Equal(expected.GetProperty("kind").GetString(), descriptor.Kind);
        Assert.Equal(expected.GetProperty("agent").GetBoolean(), descriptor.Agent);
        Assert.Equal(
            expected.GetProperty("inputSchema").GetProperty("type").GetString(),
            descriptor.InputSchema["type"]!.GetValue<string>()
        );
        Assert.Equal(
            expected.GetProperty("outputSchema").GetProperty("type").GetString(),
            descriptor.OutputSchema["type"]!.GetValue<string>()
        );

        Assert.True(JsonElement.DeepEquals(invocations[1], Send(requests[1])));

        Assert.Equal("pending", Call(session, "routeStart", "job", "tests.cancel").GetProperty("status").GetString());
        Assert.True(JsonElement.DeepEquals(invocations[0], Send(requests[2])));
        var cancelled = Send(requests[3]);
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (cancelled.GetProperty("status").GetString() == "pending" && DateTime.UtcNow < deadline)
        {
            Thread.Sleep(1);
            cancelled = Send(requests[2]);
        }
        Assert.True(JsonElement.DeepEquals(invocations[2], cancelled));

        Assert.Equal("pending", Call(session, "routeStart", "job", "tests.cancel").GetProperty("status").GetString());
        Assert.True(JsonElement.DeepEquals(invocations[3], Send(requests[4])));
    }

    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    private static WeakReference ExecuteAndRetire()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(AgenticToolTests).Assembly.Location,
        ]);
        var result = Wait(session, "dto", Call(session, "routeStart", "dto", "tests.asyncDto"));
        Assert.Equal("unloaded", result.GetProperty("value").GetProperty("name").GetString());
        session.Dispose();
        return session.UnloadedContext!;
    }
}
