using System.Reflection;
using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Http;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class HttpFoundationTests
{
    [Fact]
    public async Task FailedStop_RetainsBackendAndCanBeRetried()
    {
        var backend = new FakeHttpServerBackend(9201, stopFailures: 1);
        await using var server = new HttpServer(() => backend);
        server.MapGet("/ready", _ => HttpResults.Ok());
        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);

        await Assert.ThrowsAsync<TimeoutException>(() =>
            server.StopAsync(TestContext.Current.CancellationToken).AsTask()
        );
        Assert.Equal(HttpServerState.Stopping, server.State);
        Assert.NotNull(server.Status.Binding);
        Assert.False(backend.Stopped);
        Assert.Equal(1, backend.StopCalls);

        await server.StopAsync(TestContext.Current.CancellationToken);
        Assert.Equal(HttpServerState.Stopped, server.State);
        Assert.True(backend.Stopped);
        Assert.Equal(2, backend.StopCalls);
    }

    [Fact]
    public async Task DisposeAsync_ClosesTheLifecycleBeforeStoppingBackend()
    {
        var backend = new BlockingStopHttpServerBackend();
        var server = new HttpServer(() => backend);
        server.MapGet("/ready", _ => HttpResults.Ok());
        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);

        Task firstDispose = server.DisposeAsync().AsTask();
        await backend.StopEntered.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        Task secondDispose = server.DisposeAsync().AsTask();
        Task restart = server.StartAsync(LocalServer, TestContext.Current.CancellationToken).AsTask();
        Assert.Throws<ObjectDisposedException>(() => server.MapGet("/late", _ => HttpResults.Ok()));

        backend.AllowStop();
        await Task.WhenAll(firstDispose, secondDispose);
        await Assert.ThrowsAsync<ObjectDisposedException>(() => restart);

        Assert.Equal(HttpServerState.Stopped, server.State);
        Assert.Equal(1, backend.StartCalls);
        Assert.Equal(1, backend.StopCalls);
        Assert.Equal(1, backend.DisposeCalls);
    }

    [Fact]
    public async Task DisposeAsync_RetiresRoutesAndUnregistersTheServer()
    {
        var backend = new FakeHttpServerBackend(9203);
        var server = new HttpServer(() => backend);
        HttpRouteGroup retiredRoot = server.Routes;
        HttpRoute retiredRoute = server.MapGet("/ready", _ => HttpResults.Ok());
        Assert.True(HttpServer.IsTrackedForPlayExitForTests(server));
        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);

        await server.DisposeAsync();

        Assert.False(HttpServer.IsTrackedForPlayExitForTests(server));
        Assert.NotSame(retiredRoot, server.Routes);
        Assert.Throws<ObjectDisposedException>(() => retiredRoute.UseMiddleware((context, next) => next(context)));
        Assert.Equal(1, backend.StopCalls);
    }

    [Fact]
    public async Task AdministrativePlayExit_DoesNotWaitForAnActiveLifecycleOperation()
    {
        var backend = new BlockingStopHttpServerBackend();
        await using var server = new HttpServer(() => backend);
        server.MapGet("/ready", _ => HttpResults.Ok());
        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);

        Task stop = server.StopAsync(TestContext.Current.CancellationToken).AsTask();
        await backend.StopEntered.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        Assert.False(server.ResetForPlayExit());
        Assert.Equal(0, backend.AbandonCalls);

        backend.AllowStop();
        await stop;
    }

    [Fact]
    public async Task FailedDispose_CanBeRetriedWithoutReopeningTheServer()
    {
        var backend = new FakeHttpServerBackend(9202, stopFailures: 1);
        var server = new HttpServer(() => backend);
        server.MapGet("/ready", _ => HttpResults.Ok());
        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);

        await Assert.ThrowsAsync<TimeoutException>(() => server.DisposeAsync().AsTask());
        Assert.Equal(HttpServerState.Stopping, server.State);
        Assert.True(HttpServer.IsTrackedForPlayExitForTests(server));
        var running = Assert.Throws<HttpServerException>(() => server.Start(LocalServer));
        Assert.Equal(HttpServerError.AlreadyRunning, running.Error);

        await server.DisposeAsync();

        Assert.Equal(HttpServerState.Stopped, server.State);
        Assert.False(HttpServer.IsTrackedForPlayExitForTests(server));
        Assert.Equal(2, backend.StopCalls);
        await Assert.ThrowsAsync<ObjectDisposedException>(() =>
            server.StartAsync(LocalServer, TestContext.Current.CancellationToken).AsTask()
        );
    }

    [Fact]
    public async Task LifecycleChangesFromHandlersFailFastWithoutPoisoningTheServer()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        Exception? serviceFailure = null;
        Exception? worldFailure = null;
        server.MapGet("/service-stop", _ =>
        {
            serviceFailure = Record.Exception(server.Stop);
            return HttpResults.Ok();
        });
        server.MapWorldGet("/world-stop", _ =>
        {
            worldFailure = Record.Exception(server.Stop);
            return HttpResults.Ok();
        });

        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);
        FakeHttpServerBackend backend = Assert.Single(backends);
        Assert.Equal(200, (await backend.SendAsync("GET", "/service-stop")).StatusCode);

        ValueTask<HttpBackendResponse> worldResponse = backend.SendAsync(
            "GET",
            "/world-stop",
            execution: HttpBackendExecution.World
        );
        Assert.Equal(1, server.PumpWorldRequests());
        Assert.Equal(200, (await worldResponse).StatusCode);

        Assert.IsType<InvalidOperationException>(serviceFailure);
        Assert.IsType<InvalidOperationException>(worldFailure);
        Assert.Equal(HttpServerState.Running, server.State);
        Assert.False(backend.Stopped);
        await server.StopAsync(TestContext.Current.CancellationToken);
        Assert.Equal(HttpServerState.Stopped, server.State);
    }

    [Fact]
    public async Task FatalServiceDispatch_IsNotConvertedIntoAnHttpResponse()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        server.MapGet("/fatal", _ => throw new ScriptDispatchFatalException("fatal dispatch"));

        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);

        await Assert.ThrowsAsync<ScriptDispatchFatalException>(() => backends[0].SendAsync("GET", "/fatal").AsTask());
        await server.StopAsync(TestContext.Current.CancellationToken);
    }

    [Fact]
    public async Task Server_RestartsWithFreshBackendAndRetainedRoutes()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        server.MapGet("/health", context =>
        {
            _ = context;
            return HttpResults.Text("ready");
        });

        await server.StartAsync(
            new HttpServerOptions { Host = "127.0.0.1", Port = 0 },
            TestContext.Current.CancellationToken
        );
        Assert.Equal(HttpServerState.Running, server.State);
        Assert.Equal((ushort)9101, server.Status.Binding?.Port);
        Assert.False(server.IsReady);
        server.SetReady(true);
        Assert.True(server.IsReady);
        Assert.True(backends[0].Ready);
        Assert.Equal(1UL, server.Stats.Generation);
        Assert.Throws<HttpServerException>(() => server.MapGet("/late", context =>
            {
                _ = context;
                return HttpResults.Ok();
            }));
        Assert.Equal(200, (await backends[0].SendAsync("GET", "/health")).StatusCode);

        await server.StopAsync(TestContext.Current.CancellationToken);
        Assert.Equal(HttpServerState.Stopped, server.State);
        await server.StartAsync(
            new HttpServerOptions { Host = "127.0.0.1", Port = 0 },
            TestContext.Current.CancellationToken
        );

        Assert.Equal(2, backends.Count);
        Assert.True(backends[0].Stopped);
        Assert.Equal((ushort)9102, server.Status.Binding?.Port);
        Assert.Equal(200, (await backends[1].SendAsync("GET", "/health")).StatusCode);
        Assert.Equal(405, (await backends[1].SendAsync("POST", "/health")).StatusCode);
        Assert.Equal(404, (await backends[1].SendAsync("GET", "/missing")).StatusCode);
        await server.StopAsync(TestContext.Current.CancellationToken);
    }

    [Fact]
    public async Task GameplayRouteReset_RetiresOldHandlesAndAllowsCleanRegistration()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        HttpRoute retiredRoute = server.MapGet("/generation", _ => HttpResults.Text("old"));
        HttpRouteGroup retiredGroup = server.Group("/old");

        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);
        await server.StopAndResetGameplayRoutesAsync();

        Assert.True(backends[0].Stopped);
        Assert.Throws<InvalidOperationException>(() => retiredRoute.UseMiddleware((context, next) => next(context)));
        Assert.Throws<InvalidOperationException>(() => retiredGroup.MapGet("/late", _ => HttpResults.Ok()));

        server.MapGet("/generation", _ => HttpResults.Text("new"));
        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);
        HttpBackendResponse response = await backends[1].SendAsync("GET", "/generation");

        Assert.Equal(200, response.StatusCode);
        Assert.Equal("new", Encoding.UTF8.GetString(response.Body.Span));
        await server.StopAsync(TestContext.Current.CancellationToken);
    }

    [Fact]
    public async Task AdministrativePlayExit_AbandonsWithoutNormalStopAndRetiresRoutes()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        HttpRoute retiredRoute = server.MapGet("/generation", _ => HttpResults.Text("old"));

        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);

        Assert.True(server.ResetForPlayExit());
        Assert.Equal(HttpServerState.Stopped, server.State);
        Assert.Null(server.Status.Binding);
        Assert.Equal(0, backends[0].StopCalls);
        Assert.Equal(1, backends[0].AbandonCalls);
        Assert.Throws<InvalidOperationException>(() => retiredRoute.UseMiddleware((context, next) => next(context)));

        server.MapGet("/generation", _ => HttpResults.Text("new"));
        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);
        HttpBackendResponse response = await backends[1].SendAsync("GET", "/generation");

        Assert.Equal(200, response.StatusCode);
        Assert.Equal("new", Encoding.UTF8.GetString(response.Body.Span));
        await server.StopAsync(TestContext.Current.CancellationToken);
    }

    [Fact]
    public async Task AdministrativePlayExit_ResetAllIncludesCustomServerInstances()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var customServer = CreateServer(backends);
        HttpRoute retiredRoute = customServer.MapGet("/custom", _ => HttpResults.Ok());
        await customServer.StartAsync(LocalServer, TestContext.Current.CancellationToken);

        Assert.True(HttpServer.ResetAllForPlayExit());

        Assert.Equal(HttpServerState.Stopped, customServer.State);
        Assert.Equal(1, backends[0].AbandonCalls);
        Assert.Equal(0, backends[0].StopCalls);
        Assert.Throws<InvalidOperationException>(() => retiredRoute.UseMiddleware((context, next) => next(context)));
    }

    [Fact]
    public async Task AdministrativePlayExit_RetainsRootsUntilServiceWorkerCompletes()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        var entered = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var release = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        int cancellationCallbacks = 0;
        server.MapGet("/hold", async (_, cancellationToken) =>
        {
            using CancellationTokenRegistration registration = cancellationToken.Register(() =>
                Interlocked.Increment(ref cancellationCallbacks)
            );
            entered.TrySetResult(true);
            await release.Task.ConfigureAwait(false);
            return HttpResults.Ok();
        });

        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);
        ValueTask<HttpBackendResponse> pending = backends[0].SendAsync("GET", "/hold");
        await entered.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        Assert.False(server.ResetForPlayExit());
        Assert.Equal(HttpServerState.Stopping, server.State);
        Assert.Equal(0, Volatile.Read(ref cancellationCallbacks));

        release.TrySetResult(true);
        Assert.Equal(200, (await pending).StatusCode);

        bool reset = false;
        for (int attempt = 0; attempt < 20 && !reset; attempt++)
        {
            reset = server.ResetForPlayExit();
            if (!reset)
                await Task.Delay(10, TestContext.Current.CancellationToken);
        }

        Assert.True(reset);
        Assert.Equal(HttpServerState.Stopped, server.State);
        Assert.Equal(0, Volatile.Read(ref cancellationCallbacks));
    }

    [Fact]
    public async Task AdministrativePlayExit_CompletesQueuedWorldWorkWithoutRunningItsHandler()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        var enqueued = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var continuationEntered = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var releaseContinuation = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        int handlerCalls = 0;
        HttpRoute route = server.MapWorldGet("/hold", _ =>
        {
            Interlocked.Increment(ref handlerCalls);
            return HttpResults.Ok();
        });
        route.UseMiddleware(
            async (context, next) =>
            {
                _ = context;
                ValueTask<HttpResult> pending = next(context);
                enqueued.TrySetResult(true);
                HttpResult result = await pending;
                continuationEntered.TrySetResult(true);
                await releaseContinuation.Task.ConfigureAwait(false);
                return result;
            }
        );

        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);
        ValueTask<HttpBackendResponse> response = backends[0]
            .SendAsync("GET", "/hold", execution: HttpBackendExecution.World);
        await enqueued.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

        Assert.False(server.ResetForPlayExit());
        await continuationEntered.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        Assert.Equal(0, Volatile.Read(ref handlerCalls));

        releaseContinuation.TrySetResult(true);
        Assert.Equal(503, (await response).StatusCode);

        bool reset = false;
        for (int attempt = 0; attempt < 20 && !reset; attempt++)
        {
            reset = server.ResetForPlayExit();
            if (!reset)
                await Task.Delay(10, TestContext.Current.CancellationToken);
        }

        Assert.True(reset);
        Assert.Equal(0, Volatile.Read(ref handlerCalls));
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (
        WeakReference Context,
        WeakReference Task,
        WeakReference Handler,
        WeakReference Resolver
    ) RunCollectibleTypedOutboundGeneration()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        TimeSpan previousDrainTimeout = AcaciaHttp.PlayExitDrainTimeoutForTests;
        var context = new HttpFixtureLoadContext("HttpCollectibleOutboundGenerationTest");
        Assembly fixture = LoadCollectibleFixture(context);
        Type fixtureType = fixture.GetType("CollectibleHttpFixture", throwOnError: true)!;
        MethodInfo configure = fixtureType.GetMethod(
            "ConfigureDelayedTypedRequest",
            BindingFlags.Public | BindingFlags.Static
        )!;
        MethodInfo start = fixtureType.GetMethod(
            "StartDelayedTypedRequest",
            BindingFlags.Public | BindingFlags.Static
        )!;
        MethodInfo wait = fixtureType.GetMethod("WaitForDelayedRequest", BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo release = fixtureType.GetMethod("ReleaseDelayedRequest", BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo handlerReference = fixtureType.GetMethod(
            "HandlerReference",
            BindingFlags.Public | BindingFlags.Static
        )!;
        MethodInfo resolverReference = fixtureType.GetMethod(
            "ResolverReference",
            BindingFlags.Public | BindingFlags.Static
        )!;
        MethodInfo dropReferences = fixtureType.GetMethod(
            "DropDelayedReferences",
            BindingFlags.Public | BindingFlags.Static
        )!;
        var contextReference = new WeakReference(context);
        WeakReference? handler = null;
        WeakReference? resolver = null;
        WeakReference? task = null;
        Task<HttpResponseMessage>? pending = null;
        bool scopeActive = false;
        bool referencesDropped = false;
        bool unloadRequested = false;
        try
        {
            AcaciaHttp.PlayExitDrainTimeoutForTests = TimeSpan.FromMilliseconds(50);
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            HttpTypeRegistry.BeginGameplayScope(context);
            scopeActive = true;
            _ = configure.Invoke(null, null);
            handler = (WeakReference)handlerReference.Invoke(null, null)!;
            resolver = (WeakReference)resolverReference.Invoke(null, null)!;
            pending = (Task<HttpResponseMessage>)start.Invoke(null, null)!;
            ((Task)wait.Invoke(null, null)!).WaitAsync(TimeSpan.FromSeconds(5)).GetAwaiter().GetResult();

            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);
            Assert.Equal(-1, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);
            Assert.True(contextReference.IsAlive);
            Assert.True(handler.IsAlive);
            Assert.True(resolver.IsAlive);

            _ = release.Invoke(null, null);
            task = AssertCanceledAndReleaseTaskReference(ref pending);
            Assert.True(
                SpinWait.SpinUntil(() => AcaciaHttp.ActiveOperationCountForTests == 0, TimeSpan.FromSeconds(5))
            );
            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());

            HttpTypeRegistry.EndGameplayScope(context);
            scopeActive = false;
            _ = dropReferences.Invoke(null, null);
            referencesDropped = true;
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            context.Unload();
            unloadRequested = true;
        }
        finally
        {
            _ = release.Invoke(null, null);
            if (pending is not null)
            {
                try
                {
                    using HttpResponseMessage response = pending
                        .WaitAsync(TimeSpan.FromSeconds(5))
                        .GetAwaiter()
                        .GetResult();
                }
                catch { }
            }
            if (scopeActive)
                HttpTypeRegistry.EndGameplayScope(context);
            if (!referencesDropped)
                _ = dropReferences.Invoke(null, null);
            if (!unloadRequested)
                context.Unload();
            AcaciaHttp.PlayExitDrainTimeoutForTests = previousDrainTimeout;
            PlayModeRuntime.ResetManagedPlayForTests();
        }
        return (contextReference, task!, handler!, resolver!);
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference AssertCanceledAndReleaseTaskReference(ref Task<HttpResponseMessage>? pending)
    {
        Task<HttpResponseMessage> task = pending
            ?? throw new InvalidOperationException("The collectible HTTP request was not started.");
        var reference = new WeakReference(task);
        try
        {
            long deadline = System.Environment.TickCount64 + 5_000;
            var spinner = new SpinWait();
            while (!task.IsCompleted && System.Environment.TickCount64 < deadline)
                spinner.SpinOnce();
            Assert.True(task.IsCompleted);
            Assert.True(task.IsCanceled);
            return reference;
        }
        finally
        {
            pending = null;
        }
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (WeakReference Context, WeakReference Resolver) CreateAndReleaseGameplayJsonScope()
    {
        var context = new HttpFixtureLoadContext("HttpGameplayJsonScopeTest");
        Assembly fixture = LoadCollectibleFixture(context);
        Type resolverType = fixture.GetType("CollectibleResolver", throwOnError: true)!;
        var resolver = (IJsonTypeInfoResolver)Activator.CreateInstance(resolverType)!;
        var options = new JsonSerializerOptions { TypeInfoResolver = resolver };
        var typeInfo = (JsonTypeInfo<HttpGameplayScopedDto>)options.GetTypeInfo(typeof(HttpGameplayScopedDto));
        Assert.Same(resolver, typeInfo.OriginatingResolver);
        MethodInfo register = fixture
            .GetType("CollectibleHttpFixture", throwOnError: true)!
            .GetMethod("Register", BindingFlags.Public | BindingFlags.Static)!
            .MakeGenericMethod(typeof(HttpGameplayScopedDto));
        var contextReference = new WeakReference(context);
        var resolverReference = new WeakReference(resolver);
        bool scopeActive = false;
        try
        {
            HttpTypeRegistry.BeginGameplayScope(context);
            scopeActive = true;
            _ = register.Invoke(null, new object?[] { typeInfo });

            Assert.Equal(1, HttpTypeRegistry.ActiveGameplayRegistrationCount);
            Assert.Same(typeInfo, HttpTypeRegistry.Get<HttpGameplayScopedDto>());

            HttpTypeRegistry.EndGameplayScope(context);
            scopeActive = false;
            TargetInvocationException rejected = Assert.Throws<TargetInvocationException>(() =>
                register.Invoke(null, new object?[] { typeInfo })
            );
            Assert.IsType<InvalidOperationException>(rejected.InnerException);
            Assert.False(HttpTypeRegistry.TryGet<HttpGameplayScopedDto>(out _));
        }
        finally
        {
            if (scopeActive)
                HttpTypeRegistry.EndGameplayScope(context);
            context.Unload();
        }
        return (contextReference, resolverReference);
    }
}
