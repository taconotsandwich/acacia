using System.Net;
using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.Http;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class HttpFoundationTests
{
    [Fact]
    public async Task AcaciaHttp_PlayExitTimeoutRetainsRootUntilDelayedHandlerDrainsAndRetry()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        TimeSpan previousDrainTimeout = AcaciaHttp.PlayExitDrainTimeoutForTests;
        var handler = new UncooperativeHttpHandler();
        using var client = new HttpClient(handler);
        HttpClient previousClient = AcaciaHttp.SwapClient(client);
        Task<HttpResponseMessage>? pending = null;
        try
        {
            AcaciaHttp.PlayExitDrainTimeoutForTests = TimeSpan.FromMilliseconds(50);
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            pending = AcaciaHttp.GetAsync(
                new Uri("https://service.example/delayed-exit"),
                TestContext.Current.CancellationToken
            );
            await handler.SendEntered.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);

            Assert.Equal(
                -1,
                await Task.Run(PlayModeRuntime.InvokeBeginExit)
                    .WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken)
            );
            Assert.True(ManagedServiceStartGate.IsBlockedForTests);
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);
            Assert.False(pending.IsCompleted);
            Assert.Throws<InvalidOperationException>(() =>
            {
                _ = AcaciaHttp.GetAsync(
                    new Uri("https://service.example/rejected"),
                    TestContext.Current.CancellationToken
                );
            });

            handler.AllowSend();
            OperationCanceledException cancellation = await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
                pending
            );
            Assert.True(cancellation.CancellationToken.CanBeCanceled);
            Assert.True(
                SpinWait.SpinUntil(() => AcaciaHttp.ActiveOperationCountForTests == 0, TimeSpan.FromSeconds(5))
            );

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            using HttpResponseMessage fresh = await AcaciaHttp.GetAsync(
                new Uri("https://service.example/fresh-generation"),
                TestContext.Current.CancellationToken
            );
            Assert.Equal(HttpStatusCode.NoContent, fresh.StatusCode);
        }
        finally
        {
            handler.AllowSend();
            if (pending is not null)
            {
                try
                {
                    using HttpResponseMessage response = await pending;
                }
                catch { }
            }
            AcaciaHttp.PlayExitDrainTimeoutForTests = previousDrainTimeout;
            PlayModeRuntime.ResetManagedPlayForTests();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public async Task RefusedReloadResume_ReopensGateHttpAndServersWhileDelayedOperationDrains()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        TimeSpan previousDrainTimeout = AcaciaHttp.PlayExitDrainTimeoutForTests;
        var handler = new UncooperativeHttpHandler();
        using var client = new HttpClient(handler);
        HttpClient previousClient = AcaciaHttp.SwapClient(client);
        Task<HttpResponseMessage>? delayed = null;
        var server = new HttpServer(static () => new FakeHttpServerBackend(9210));
        try
        {
            AcaciaHttp.PlayExitDrainTimeoutForTests = TimeSpan.FromMilliseconds(50);
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            server.MapGet("/health", static _ => HttpResults.Text("ok"));
            delayed = AcaciaHttp.GetAsync(
                new Uri("https://service.example/delayed-reload"),
                TestContext.Current.CancellationToken
            );
            await handler.SendEntered.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);

            Assert.Equal(
                -1,
                await Task.Run(PlayModeRuntime.InvokeBeginExit)
                    .WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken)
            );
            Assert.True(ManagedServiceStartGate.IsBlockedForTests);

            Assert.Equal(0, PlayModeRuntime.InvokeResumeGeneration());
            Assert.True(ManagedServiceStartGate.IsActive);
            Assert.False(ManagedServiceStartGate.IsBlockedForTests);
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);

            using var freshClient = new HttpClient(new TextHttpHandler("live-again"));
            AcaciaHttp.Configure(freshClient);
            using HttpResponseMessage reopened = await AcaciaHttp
                .GetAsync(
                    new Uri("https://service.example/after-refused-reload"),
                    TestContext.Current.CancellationToken
                )
                .WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
            Assert.Equal("live-again", await reopened.Content.ReadAsStringAsync(TestContext.Current.CancellationToken));

            server.MapGet("/after-refused-reload", static _ => HttpResults.Text("ok"));
            await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);
            Assert.True(server.IsRunning);

            handler.AllowSend();
            await Assert.ThrowsAnyAsync<OperationCanceledException>(() => delayed);
            Assert.True(
                SpinWait.SpinUntil(() => AcaciaHttp.ActiveOperationCountForTests == 0, TimeSpan.FromSeconds(5))
            );

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
        }
        finally
        {
            handler.AllowSend();
            if (delayed is not null)
            {
                try
                {
                    using HttpResponseMessage response = await delayed;
                }
                catch { }
            }
            AcaciaHttp.PlayExitDrainTimeoutForTests = previousDrainTimeout;
            PlayModeRuntime.ResetManagedPlayForTests();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public async Task AcaciaHttp_PlayExitWaitsForFinalPublicCompletionPublication()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        TimeSpan previousDrainTimeout = AcaciaHttp.PlayExitDrainTimeoutForTests;
        using var client = new HttpClient(new TextHttpHandler("complete"));
        HttpClient previousClient = AcaciaHttp.SwapClient(client);
        var publicationEntered = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var releasePublication = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        Task<HttpResponseMessage>? pending = null;
        try
        {
            AcaciaHttp.PlayExitDrainTimeoutForTests = TimeSpan.FromMilliseconds(50);
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            AcaciaHttp.BeforeCompletionPublicationForTests = () =>
            {
                publicationEntered.TrySetResult(true);
                releasePublication.Task.GetAwaiter().GetResult();
            };
            pending = Task.Run(() => AcaciaHttp.GetAsync(new Uri("https://service.example/publication")));
            await publicationEntered.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);
            Assert.False(pending.IsCompleted);
            Assert.Equal(
                -1,
                await Task.Run(PlayModeRuntime.InvokeBeginExit)
                    .WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken)
            );
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);

            releasePublication.TrySetResult(true);
            using HttpResponseMessage response = await pending.WaitAsync(
                TimeSpan.FromSeconds(5),
                TestContext.Current.CancellationToken
            );
            Assert.Equal("complete", await response.Content.ReadAsStringAsync(TestContext.Current.CancellationToken));
            Assert.True(
                SpinWait.SpinUntil(() => AcaciaHttp.ActiveOperationCountForTests == 0, TimeSpan.FromSeconds(5))
            );
            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
        }
        finally
        {
            releasePublication.TrySetResult(true);
            AcaciaHttp.BeforeCompletionPublicationForTests = null;
            if (pending is not null)
            {
                try
                {
                    using HttpResponseMessage response = await pending;
                }
                catch { }
            }
            AcaciaHttp.PlayExitDrainTimeoutForTests = previousDrainTimeout;
            PlayModeRuntime.ResetManagedPlayForTests();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

#if ACACIA_BROWSER
    [Fact]
    public async Task Browser_AcaciaHttpPlayExitAbandonsInFlightPublication()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        using var client = new HttpClient(new TextHttpHandler("stale"));
        HttpClient previousClient = AcaciaHttp.SwapClient(client);
        var publicationEntered = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var releasePublication = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        Task<HttpResponseMessage>? abandoned = null;
        try
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            AcaciaHttp.BeforeCompletionPublicationForTests = () =>
            {
                publicationEntered.TrySetResult(true);
                releasePublication.Task.GetAwaiter().GetResult();
            };
            Task creation = Task.Run(
                () =>
                {
                    abandoned = AcaciaHttp.GetAsync(new Uri("https://service.example/browser-publication"));
                },
                TestContext.Current.CancellationToken
            );
            await publicationEntered.Task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            releasePublication.TrySetResult(true);
            await creation.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);

            Assert.NotNull(abandoned);
            Assert.False(abandoned.IsCompleted);
            Assert.Equal(0, AcaciaHttp.ActiveOperationCountForTests);
        }
        finally
        {
            releasePublication.TrySetResult(true);
            AcaciaHttp.BeforeCompletionPublicationForTests = null;
            PlayModeRuntime.ResetManagedPlayForTests();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public async Task Browser_AcaciaHttpPlayExitAbandonsCanceledPublicCompletion()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        var handler = new CancellationObservingHttpHandler();
        using var client = new HttpClient(handler);
        HttpClient previousClient = AcaciaHttp.SwapClient(client);
        try
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            Task<HttpResponseMessage> pending = AcaciaHttp.GetAsync(
                new Uri("https://service.example/browser-cancel"),
                TestContext.Current.CancellationToken
            );
            await handler.SendEntered.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            await handler.CancellationObserved.WaitAsync(
                TimeSpan.FromSeconds(2),
                TestContext.Current.CancellationToken
            );
            await Task.Delay(50, TestContext.Current.CancellationToken);

            Assert.False(pending.IsCompleted);
            Assert.Equal(0, AcaciaHttp.ActiveOperationCountForTests);
        }
        finally
        {
            PlayModeRuntime.ResetManagedPlayForTests();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public async Task Browser_AcaciaHttpLateCompletionIsDisposedAndCannotReachNextGeneration()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        using var lateResponse = new TrackingHttpResponseMessage(HttpStatusCode.NoContent);
        var lateHandler = new UncooperativeResponseHttpHandler(lateResponse);
        using var lateClient = new HttpClient(lateHandler);
        HttpClient previousClient = AcaciaHttp.SwapClient(lateClient);
        using var freshResponse = new HttpResponseMessage(HttpStatusCode.NoContent);
        var freshHandler = new GatedHttpHandler(freshResponse);
        using var freshClient = new HttpClient(freshHandler);
        try
        {
            Task<HttpResponseMessage> abandoned = AcaciaHttp.GetAsync(
                new Uri("https://service.example/browser-late"),
                TestContext.Current.CancellationToken
            );
            await lateHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            AcaciaHttp.Configure(freshClient, previousOptions);
            Task<HttpResponseMessage> fresh = AcaciaHttp.GetAsync(
                new Uri("https://service.example/browser-fresh"),
                TestContext.Current.CancellationToken
            );
            await freshHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);

            lateHandler.AllowSend();
            await lateResponse.Disposed.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
            await Task.Delay(50, TestContext.Current.CancellationToken);
            Assert.False(abandoned.IsCompleted);
            Assert.False(fresh.IsCompleted);
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);

            freshHandler.AllowSend();
            using HttpResponseMessage completedFresh = await fresh.WaitAsync(
                TimeSpan.FromSeconds(2),
                TestContext.Current.CancellationToken
            );
            Assert.Same(freshResponse, completedFresh);
            Assert.True(
                SpinWait.SpinUntil(() => AcaciaHttp.ActiveOperationCountForTests == 0, TimeSpan.FromSeconds(2))
            );
            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
        }
        finally
        {
            lateHandler.AllowSend();
            freshHandler.AllowSend();
            PlayModeRuntime.ResetManagedPlayForTests();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }
#endif

    [Fact]
    public async Task AcaciaHttp_UnrelatedCancellationIsNotMappedToTimeout()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        using var cancellation = new CancellationTokenSource();
        cancellation.Cancel();
        using var client = new HttpClient(new UnrelatedCancellationHttpHandler(cancellation.Token));
        HttpClient previousClient = AcaciaHttp.SwapClient(client);
        try
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            _ = await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
                AcaciaHttp.GetAsync(new Uri("https://service.example/unrelated"), TestContext.Current.CancellationToken)
            );
            Assert.True(
                SpinWait.SpinUntil(() => AcaciaHttp.ActiveOperationCountForTests == 0, TimeSpan.FromSeconds(5))
            );
        }
        finally
        {
            PlayModeRuntime.ResetManagedPlayForTests();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public async Task AcaciaHttp_GenerationAndCallerCancellationKeepTheirClassification()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        var generationHandler = new GatedHttpHandler(new HttpResponseMessage(HttpStatusCode.NoContent));
        using var generationClient = new HttpClient(generationHandler);
        HttpClient previousClient = AcaciaHttp.SwapClient(generationClient);
        var callerHandler = new GatedHttpHandler(new HttpResponseMessage(HttpStatusCode.NoContent));
        using var callerClient = new HttpClient(callerHandler);
        using var callerCancellation = new CancellationTokenSource();
        try
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            Task<HttpResponseMessage> generationRequest = AcaciaHttp.GetAsync(
                new Uri("https://service.example/generation-cancel"),
                TestContext.Current.CancellationToken
            );
            await generationHandler.SendEntered.WaitAsync(
                TimeSpan.FromSeconds(5),
                TestContext.Current.CancellationToken
            );
            Assert.Equal(0, await Task.Run(PlayModeRuntime.InvokeBeginExit));
            OperationCanceledException generationFailure = await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
                generationRequest
            );
            Assert.True(generationFailure.CancellationToken.CanBeCanceled);
            Assert.Equal(0, PlayModeRuntime.InvokeExit());

            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            AcaciaHttp.Configure(callerClient, previousOptions);
            Task<HttpResponseMessage> callerRequest = AcaciaHttp.GetAsync(
                new Uri("https://service.example/caller-cancel"),
                callerCancellation.Token
            );
            await callerHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
            callerCancellation.Cancel();
            OperationCanceledException callerFailure = await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
                callerRequest
            );
            Assert.Equal(callerCancellation.Token, callerFailure.CancellationToken);
            Assert.True(
                SpinWait.SpinUntil(() => AcaciaHttp.ActiveOperationCountForTests == 0, TimeSpan.FromSeconds(5))
            );
        }
        finally
        {
            generationHandler.AllowSend();
            callerHandler.AllowSend();
            PlayModeRuntime.ResetManagedPlayForTests();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public async Task NativeRequestDeadline_CapsManagedDispatchWithoutRestartingTheClock()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        int handlerCalls = 0;
        server.MapGet("/slow", async (_, cancellationToken) =>
        {
            Interlocked.Increment(ref handlerCalls);
            await Task.Delay(Timeout.InfiniteTimeSpan, cancellationToken);
            return HttpResults.Ok();
        });

        await server.StartAsync(
            new HttpServerOptions { Host = "127.0.0.1", RequestTimeout = TimeSpan.FromSeconds(10) },
            TestContext.Current.CancellationToken
        );
        FakeHttpServerBackend backend = Assert.Single(backends);

        HttpBackendResponse expired = await backend.SendAsync("GET", "/slow", remainingTimeoutMilliseconds: 0);
        HttpBackendResponse capped = await backend
            .SendAsync("GET", "/slow", remainingTimeoutMilliseconds: 25)
            .AsTask()
            .WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);

        Assert.Equal(504, expired.StatusCode);
        Assert.Equal(504, capped.StatusCode);
        Assert.Equal(1, handlerCalls);
        await server.StopAsync(TestContext.Current.CancellationToken);
    }

    [Fact]
    public async Task WorldRoute_RunsSynchronouslyDuringPump_WithGroupsAndMiddleware()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        var order = new List<string>();
        var queued = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        int worldThreadId = 0;

        server.UseMiddleware(
            async (context, next) =>
            {
                _ = context;
                order.Add("server-before");
                HttpResult result = await next(context);
                order.Add("server-after");
                return result;
            }
        );
        HttpRouteGroup api = server.Group("/api");
        api.UseMiddleware(
            async (context, next) =>
            {
                order.Add("group-before");
                HttpResult result = await next(context);
                order.Add("group-after");
                return result;
            }
        );
        HttpRoute route = api.MapWorldPost("/players/{playerId}", context =>
        {
            order.Add("handler");
            worldThreadId = System.Environment.CurrentManagedThreadId;
            Assert.True(context.Request.TryGetQuery("tag", out IReadOnlyList<string>? tags));
            Assert.Equal(new[] { "one", "two" }, tags);
            return HttpResults.Text(context.RouteValue("playerId"));
        });
        route.UseMiddleware(
            async (context, next) =>
            {
                order.Add("route-before");
                ValueTask<HttpResult> pending = next(context);
                queued.TrySetResult(true);
                HttpResult result = await pending;
                order.Add("route-after");
                return result;
            }
        );

        await server.StartAsync(LocalServer, TestContext.Current.CancellationToken);
        FakeHttpServerBackend backend = Assert.Single(backends);
        ValueTask<HttpBackendResponse> response = backend.SendAsync(
            "POST",
            "/api/players/player-9",
            queryString: "?tag=one&tag=two",
            execution: HttpBackendExecution.World
        );

        await queued.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        int pumpThreadId = System.Environment.CurrentManagedThreadId;
        Assert.Equal(1, server.PumpWorldRequests());
        HttpBackendResponse result = await response;

        Assert.Equal(200, result.StatusCode);
        Assert.Equal("player-9", Encoding.UTF8.GetString(result.Body.Span));
        Assert.Equal(pumpThreadId, worldThreadId);
        Assert.Equal(
            new[]
            {
                "server-before",
                "group-before",
                "route-before",
                "handler",
                "route-after",
                "group-after",
                "server-after",
            },
            order
        );
        await server.StopAsync(TestContext.Current.CancellationToken);
    }

    [Fact]
    public async Task WorldQueue_IsBoundedAndStopDrainsPendingRequests()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        int enqueued = 0;
        var bothAttempted = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        var thirdAttempted = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);

        HttpRoute route = server.MapWorldPost("/mutate", context =>
        {
            _ = context;
            return HttpResults.Ok();
        });
        route.UseMiddleware(
            async (context, next) =>
            {
                ValueTask<HttpResult> result = next(context);
                int attempt = Interlocked.Increment(ref enqueued);
                if (attempt == 2)
                    bothAttempted.TrySetResult(true);
                else if (attempt == 3)
                    thirdAttempted.TrySetResult(true);
                return await result;
            }
        );

        await server.StartAsync(
            new HttpServerOptions
            {
                Host = "127.0.0.1",
                MaxPendingWorldRequests = 1,
                MaxConcurrentRequests = 2,
            },
            TestContext.Current.CancellationToken
        );
        FakeHttpServerBackend backend = Assert.Single(backends);
        ValueTask<HttpBackendResponse> first = backend.SendAsync(
            "POST",
            "/mutate",
            execution: HttpBackendExecution.World
        );
        ValueTask<HttpBackendResponse> second = backend.SendAsync(
            "POST",
            "/mutate",
            execution: HttpBackendExecution.World
        );

        await bothAttempted.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        Assert.Equal(1, server.PumpWorldRequests());
        HttpBackendResponse[] results = [await first, await second];
        Assert.Equal(new[] { 200, 429 }, results.Select(result => result.StatusCode).Order().ToArray());

        ValueTask<HttpBackendResponse> pending = backend.SendAsync(
            "POST",
            "/mutate",
            execution: HttpBackendExecution.World
        );
        await thirdAttempted.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        await server.StopAsync(TestContext.Current.CancellationToken);
        Assert.Equal(503, (await pending).StatusCode);
    }

    [Fact]
    public async Task WorldPump_PreservesFifoAndHonorsItsByteBudget()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        var order = new List<byte>();
        server.MapWorldPost("/ordered", context =>
        {
            order.Add(context.Request.Body.Span[0]);
            return HttpResults.Ok();
        });

        await server.StartAsync(
            new HttpServerOptions
            {
                Host = "127.0.0.1",
                MaxWorldRequestsPerPump = 8,
                MaxWorldWorkBytesPerPump = 3,
            },
            TestContext.Current.CancellationToken
        );
        FakeHttpServerBackend backend = Assert.Single(backends);
        HttpBackendResponse oversized = await backend.SendAsync(
            "POST",
            "/ordered",
            new byte[] { 9, 0, 0, 0 },
            execution: HttpBackendExecution.World
        );

        Assert.Equal(413, oversized.StatusCode);
        Assert.Empty(order);

        ValueTask<HttpBackendResponse> first = backend.SendAsync(
            "POST",
            "/ordered",
            new byte[] { 1, 0 },
            execution: HttpBackendExecution.World
        );
        ValueTask<HttpBackendResponse> second = backend.SendAsync(
            "POST",
            "/ordered",
            new byte[] { 2, 0, 0 },
            execution: HttpBackendExecution.World
        );

        Assert.Equal(1, server.PumpWorldRequests());
        Assert.Equal(new byte[] { 1 }, order);
        Assert.Equal(200, (await first).StatusCode);
        Assert.False(second.IsCompleted);
        Assert.Equal(1, server.PumpWorldRequests());
        Assert.Equal(200, (await second).StatusCode);
        Assert.Equal(new byte[] { 1, 2 }, order);
        await server.StopAsync(TestContext.Current.CancellationToken);
    }
}
