using System.Text.Json;
using Acacia.Editor.Routes;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class RouteTests
{
    [Route(
        "Tests.Editor.Session.Echo",
        Scope = RouteScope.Session,
        Description = "Echo a typed argument",
        Kind = RouteKind.Query,
        Agent = true
    )]
    internal static string Echo(string value) => value;

    [Route("Tests.Editor.Session.Fail", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
    internal static void Fail() => throw new RouteException("expected_failure", "Fixture failure");

    internal sealed record Item(string Name, int Count);

    [Route("Tests.Editor.Session.Items", Scope = RouteScope.Session, Kind = RouteKind.Query, Agent = true)]
    internal static List<Item> Items(List<Item> items) => items;

    [Fact]
    public void Generated_declarations_dispatch_and_retire_with_session()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(RouteTests).Assembly.Location,
        ]);
        var declared = Assert.Single(session.Declarations.Routes, entry => entry.Name == "Tests.Editor.Session.Echo");
        Assert.Equal(("session", "query", true), (declared.Scope, declared.Kind, declared.Agent));
        var defaults = Assert.Single(session.Declarations.Routes, entry => entry.Name == "Tests.Editor.Session.Fail");
        Assert.Equal(("mutation", true, ""), (defaults.Kind, defaults.Agent, defaults.Description));
        var descriptors = session.Routes.List();
        var descriptor = Assert.Single(descriptors, entry => entry.Name == "Tests.Editor.Session.Echo");
        Assert.Equal("object", descriptor.InputSchema["type"]!.GetValue<string>());
        Assert.False(descriptor.InputSchema["additionalProperties"]!.GetValue<bool>());
        Assert.Equal("string", descriptor.OutputSchema["type"]!.GetValue<string>());
        JsonElement Run(string name, string args) =>
            Call(session, "routeStart", "test", name, args).GetProperty("outcome");
        Assert.Equal(
            "hello",
            Run("Tests.Editor.Session.Echo", "{\"value\":\"hello\"}").GetProperty("value").GetString()
        );
        Assert.Equal(
            "invalid_arguments",
            Run("Tests.Editor.Session.Echo", "{}").GetProperty("error").GetProperty("code").GetString()
        );
        Assert.Equal(
            "invalid_arguments",
            Run("Tests.Editor.Session.Echo", "{\"value\":null}").GetProperty("error").GetProperty("code").GetString()
        );
        Assert.Equal(
            "expected_failure",
            Run("Tests.Editor.Session.Fail", "{}").GetProperty("error").GetProperty("code").GetString()
        );
        var result = Run("Tests.Editor.Session.Items", "{\"items\":[{\"name\":\"kept\",\"count\":3}]}");
        Assert.True(result.TryGetProperty("value", out var items), result.ToString());
        Assert.Equal("kept", items[0].GetProperty("name").GetString());
        Assert.Equal(3, items[0].GetProperty("count").GetInt32());
        session.Dispose();
        Assert.Empty(session.Routes.List());
        Assert.Throws<ObjectDisposedException>(() => Run("Tests.Editor.Session.Echo", "{\"value\":\"late\"}"));
    }

    [Route("Tests.Editor.Session.Async", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
    internal static async Task<int> Async(CancellationToken cancellation, int value)
    {
        var thread = Environment.CurrentManagedThreadId;
        await Task.Delay(20, cancellation);
        Assert.Equal(thread, Environment.CurrentManagedThreadId);
        return value;
    }

    [Route("Tests.Editor.Session.ValueTask", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
    internal static async ValueTask<string> ValueTaskRoute(string value)
    {
        await Task.Yield();
        return value;
    }

    [Route("Tests.Editor.Session.Cancel", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
    internal static async ValueTask Cancel(CancellationToken cancellation) =>
        await Task.Delay(Timeout.Infinite, cancellation);

    [Route("Tests.Editor.Session.External", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
    internal static async Task External(string key) => await (Task)AppDomain.CurrentDomain.GetData(key)!;

    [Route("Tests.Editor.Session.Stubborn", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
    internal static async Task Stubborn(string key)
    {
        await (Task)AppDomain.CurrentDomain.GetData(key)!;
        AppDomain.CurrentDomain.SetData(key, "continued");
    }

    [Route("Tests.Editor.Session.OffThread", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
    internal static async Task OffThread() => await Task.Run(Acacia.Editor.Diagnostics.EditorConsole.Clear);

    [Route("Tests.Editor.Session.AsyncDto", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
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
            session.InvokeRoutes(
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
            typeof(RouteTests).Assembly.Location,
        ]);
        var descriptor = Assert.Single(session.Routes.List(), entry => entry.Name == "Tests.Editor.Session.Async");
        Assert.Null(descriptor.InputSchema["properties"]!["cancellation"]);
        Assert.Equal("integer", descriptor.OutputSchema["type"]!.GetValue<string>());
        var key = Guid.NewGuid().ToString();
        var gate = new TaskCompletionSource();
        AppDomain.CurrentDomain.SetData(key, gate.Task);
        try
        {
            var gated = Call(
                session,
                "routeStart",
                "gated",
                "Tests.Editor.Session.External",
                JsonSerializer.Serialize(new { key })
            );
            Assert.Equal("pending", gated.GetProperty("status").GetString());
            gate.SetResult();
            Wait(session, "gated", gated);
        }
        finally
        {
            gate.TrySetResult();
            AppDomain.CurrentDomain.SetData(key, null);
        }
        var result = Call(session, "routeStart", "async", "Tests.Editor.Session.Async", "{\"value\":42}");
        Assert.Equal(42, Wait(session, "async", result).GetProperty("value").GetInt32());
        result = Call(session, "routeStart", "value", "Tests.Editor.Session.ValueTask", "{\"value\":\"kept\"}");
        Assert.Equal("kept", Wait(session, "value", result).GetProperty("value").GetString());
        result = Call(session, "routeStart", "cancel", "Tests.Editor.Session.Cancel");
        Assert.Equal("pending", result.GetProperty("status").GetString());
        result = Call(session, "routeCancel", "cancel");
        Assert.Equal("cancelled", Wait(session, "cancel", result).GetProperty("error").GetProperty("code").GetString());
        result = Call(session, "routeStart", "offThread", "Tests.Editor.Session.OffThread");
        Assert.Contains(
            "owning thread",
            Wait(session, "offThread", result).GetProperty("error").GetProperty("message").GetString()
        );
    }

    // Long enough for a few turns of the session, short enough for a test.
    private static readonly TimeSpan Grace = TimeSpan.FromMilliseconds(200);

    [Fact]
    public void Retirement_cuts_off_an_uncooperative_task_after_the_grace_period()
    {
        var key = Guid.NewGuid().ToString();
        var gate = new TaskCompletionSource();
        AppDomain.CurrentDomain.SetData(key, gate.Task);
        var warnings = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            [typeof(RouteTests).Assembly.Location],
            cancelGrace: Grace
        );
        try
        {
            var result = Call(
                session,
                "routeStart",
                "stubborn",
                "Tests.Editor.Session.Stubborn",
                JsonSerializer.Serialize(new { key })
            );
            Assert.Equal("pending", result.GetProperty("status").GetString());

            session.Stop(warnings.Add);
            Assert.Empty(session.Routes.List());
            Assert.NotNull(session.UnloadedContext);
            Assert.Contains("cut off: route 'Tests.Editor.Session.Stubborn'.", Assert.Single(warnings));

            gate.SetResult();
            Assert.Same(gate.Task, AppDomain.CurrentDomain.GetData(key));
        }
        finally
        {
            gate.TrySetResult();
            AppDomain.CurrentDomain.SetData(key, null);
        }
    }

    [Fact]
    public void Abandoning_forgets_an_uncooperative_task_and_retirement_cuts_it_off()
    {
        var key = Guid.NewGuid().ToString();
        var later = Guid.NewGuid().ToString();
        var gate = new TaskCompletionSource();
        var never = new TaskCompletionSource();
        AppDomain.CurrentDomain.SetData(key, gate.Task);
        AppDomain.CurrentDomain.SetData(later, never.Task);
        var warnings = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            [typeof(RouteTests).Assembly.Location],
            cancelGrace: Grace
        );
        void Abandon(string id, string data)
        {
            var args = JsonSerializer.Serialize(new { key = data });
            Assert.Equal(
                "pending",
                Call(session, "routeStart", id, "Tests.Editor.Session.Stubborn", args).GetProperty("status").GetString()
            );
            Assert.Equal("pending", Call(session, "routeCancel", id).GetProperty("status").GetString());
            var abandoned = Call(session, "routeAbandon", id);
            Assert.Equal("complete", abandoned.GetProperty("status").GetString());
            Assert.Equal(
                "abandoned",
                abandoned.GetProperty("outcome").GetProperty("error").GetProperty("code").GetString()
            );
            Assert.Throws<InvalidOperationException>(() => Call(session, "routePoll", id));
        }

        try
        {
            Abandon("job", key);
            gate.SetResult();
            // The session runs one queue, so any pump continues the abandoned
            // task on the session thread, with the code it belongs to loaded.
            Wait(session, "other", Call(session, "routeStart", "other", "Tests.Editor.Session.Async", "{\"value\":1}"));
            Assert.Equal("continued", AppDomain.CurrentDomain.GetData(key));

            // A forgotten task that never ends cannot keep the code loaded.
            Abandon("late", later);
            session.Stop(warnings.Add);
            Assert.NotNull(session.UnloadedContext);
            Assert.Contains("cut off: route 'Tests.Editor.Session.Stubborn'.", Assert.Single(warnings));
            never.SetResult();
            Assert.Same(never.Task, AppDomain.CurrentDomain.GetData(later));
        }
        finally
        {
            gate.TrySetResult();
            never.TrySetResult();
            AppDomain.CurrentDomain.SetData(key, null);
            AppDomain.CurrentDomain.SetData(later, null);
        }
    }

    [Fact]
    public void Retirement_cancels_the_pending_work_and_cuts_off_what_does_not_settle()
    {
        var gate = new TaskCompletionSource();
        var steps = new List<string>();
        var warnings = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(
            [typeof(RouteTests).Assembly.Location],
            cancelGrace: Grace
        );
        try
        {
            var cancel = Call(session, "routeStart", "cancel", "Tests.Editor.Session.Cancel");
            Assert.Equal("pending", cancel.GetProperty("status").GetString());
            session.Invoke(ResumeThenWait);
            Assert.Empty(steps);

            session.Stop(warnings.Add);
            // The route ends when its token is cancelled, and the callback
            // runs up to the await that never resumes.
            Assert.Equal(new[] { "resumed" }, steps);
            Assert.NotNull(session.UnloadedContext);
            Assert.Contains("cut off: an editor callback.", Assert.Single(warnings));

            gate.SetResult();
            Assert.Equal(new[] { "resumed" }, steps);
        }
        finally
        {
            gate.TrySetResult();
        }

        async void ResumeThenWait()
        {
            await Task.Yield();
            steps.Add("resumed");
            await gate.Task;
            steps.Add("finished");
        }
    }

    [Fact]
    public async Task Executed_async_routes_release_their_collectible_code_and_result_types()
    {
        var unloaded = ExecuteAndRetire();
        var warnings = new List<string>();
        await EditorCodeUnloadWatch.Watch(unloaded, warnings.Add);
        Assert.Empty(warnings);
        Assert.False(unloaded.IsAlive);
    }

    [Route(
        "Fixture.Editor.Session.Echo",
        Scope = RouteScope.Session,
        Description = "Echo a value.",
        Kind = RouteKind.Query,
        Agent = true
    )]
    internal static string FixtureEcho(string value) => value;

    [Route(
        "Fixture.Editor.Window.Refresh",
        Scope = RouteScope.Window,
        Kind = RouteKind.Mutation,
        Agent = false,
        Description = "Refresh a window."
    )]
    internal static void FixtureRefresh() { }

    private static JsonDocument ContractFixture(
        string name,
        [System.Runtime.CompilerServices.CallerFilePath] string source = ""
    ) =>
        JsonDocument.Parse(
            File.ReadAllText(
                Path.Combine(
                    Path.GetDirectoryName(source)!,
                    "../../../../crates/acacia-scripting-tools/tests/fixtures",
                    name
                )
            )
        );

    // The Rust side reads these same messages, in acacia-scripting-tools.
    [Fact]
    public void Managed_routes_read_and_answer_the_shared_contract_messages()
    {
        using var fixture = ContractFixture("provider_messages.json");
        var requests = fixture.RootElement.GetProperty("requests");
        var invocations = fixture.RootElement.GetProperty("invocations");
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(RouteTests).Assembly.Location,
        ]);
        JsonElement Send(JsonElement request) =>
            JsonSerializer.SerializeToElement(session.InvokeRoutes(request.GetRawText()));

        var listed = (RouteDescriptor[])session.InvokeRoutes(requests[0].GetRawText());
        foreach (var expected in fixture.RootElement.GetProperty("descriptors").EnumerateArray())
        {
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
        }

        Assert.True(JsonElement.DeepEquals(invocations[1], Send(requests[1])));

        Assert.Equal(
            "pending",
            Call(session, "routeStart", "job", "Tests.Editor.Session.Cancel").GetProperty("status").GetString()
        );
        Assert.True(JsonElement.DeepEquals(invocations[0], Send(requests[2])));
        var cancelled = Send(requests[3]);
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (cancelled.GetProperty("status").GetString() == "pending" && DateTime.UtcNow < deadline)
        {
            Thread.Sleep(1);
            cancelled = Send(requests[2]);
        }
        Assert.True(JsonElement.DeepEquals(invocations[2], cancelled));

        Assert.Equal(
            "pending",
            Call(session, "routeStart", "job", "Tests.Editor.Session.Cancel").GetProperty("status").GetString()
        );
        Assert.True(JsonElement.DeepEquals(invocations[3], Send(requests[4])));
    }

    [Fact]
    public void A_route_failure_is_an_editor_host_exception()
    {
        var error = Assert.IsAssignableFrom<EditorHostException>(Record.Exception(Fail));
        Assert.Equal(EditorHostErrorKind.State, error.Kind);
        Assert.Equal("expected_failure", Assert.IsType<RouteException>(error).Code);
    }

    // The Rust side holds its own rule to these same names, in acacia-scripting-tools.
    [Fact]
    public void A_table_takes_exactly_the_shared_route_names()
    {
        using var fixture = ContractFixture("route_names.json");
        Assert.NotEqual(0, fixture.RootElement.GetArrayLength());
        foreach (var entry in fixture.RootElement.EnumerateArray())
        {
            var name = entry.GetProperty("name").GetString()!;
            var scope = Enum.Parse<RouteScope>(entry.GetProperty("scope").GetString()!, ignoreCase: true);
            var refusal = Record.Exception(() =>
                RouteEntry.Create<Item, string>(name, "", scope, RouteKind.Query, agent: true, (item, _) =>
                    ValueTask.FromResult(item.Name)
                )
            );
            if (entry.GetProperty("valid").GetBoolean())
                Assert.Null(refusal);
            else
                Assert.StartsWith($"Route '{name}': ", Assert.IsType<ArgumentException>(refusal).Message);
        }
    }

    [System.Runtime.CompilerServices.MethodImpl(System.Runtime.CompilerServices.MethodImplOptions.NoInlining)]
    private static WeakReference ExecuteAndRetire()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(RouteTests).Assembly.Location,
        ]);
        var result = Wait(session, "dto", Call(session, "routeStart", "dto", "Tests.Editor.Session.AsyncDto"));
        Assert.Equal("unloaded", result.GetProperty("value").GetProperty("name").GetString());
        session.Dispose();
        return session.UnloadedContext!;
    }
}
