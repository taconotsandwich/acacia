using System.Net;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;
using Acacia.Engine.Http;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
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
            pending = AcaciaHttp.GetAsync(new Uri("https://service.example/delayed-exit"));
            await handler.SendEntered.WaitAsync(TimeSpan.FromSeconds(5));
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);

            Assert.Equal(
                -1,
                await Task.Run(PlayModeRuntime.InvokeBeginExit)
                    .WaitAsync(TimeSpan.FromSeconds(5)));
            Assert.True(ManagedServiceStartGate.IsBlockedForTests);
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);
            Assert.False(pending.IsCompleted);
            Assert.Throws<InvalidOperationException>(() =>
            {
                _ = AcaciaHttp.GetAsync(new Uri("https://service.example/rejected"));
            });

            handler.AllowSend();
            OperationCanceledException cancellation =
                await Assert.ThrowsAnyAsync<OperationCanceledException>(() => pending);
            Assert.True(cancellation.CancellationToken.CanBeCanceled);
            Assert.True(SpinWait.SpinUntil(
                () => AcaciaHttp.ActiveOperationCountForTests == 0,
                TimeSpan.FromSeconds(5)));

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            using HttpResponseMessage fresh = await AcaciaHttp.GetAsync(
                new Uri("https://service.example/fresh-generation"));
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
                catch
                {
                }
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
        var publicationEntered = new TaskCompletionSource<bool>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        var releasePublication = new TaskCompletionSource<bool>(
            TaskCreationOptions.RunContinuationsAsynchronously);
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
            pending = Task.Run(() => AcaciaHttp.GetAsync(
                new Uri("https://service.example/publication")));
            await publicationEntered.Task.WaitAsync(TimeSpan.FromSeconds(5));

            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);
            Assert.False(pending.IsCompleted);
            Assert.Equal(
                -1,
                await Task.Run(PlayModeRuntime.InvokeBeginExit)
                    .WaitAsync(TimeSpan.FromSeconds(5)));
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);

            releasePublication.TrySetResult(true);
            using HttpResponseMessage response = await pending.WaitAsync(TimeSpan.FromSeconds(5));
            Assert.Equal("complete", await response.Content.ReadAsStringAsync());
            Assert.True(SpinWait.SpinUntil(
                () => AcaciaHttp.ActiveOperationCountForTests == 0,
                TimeSpan.FromSeconds(5)));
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
                catch
                {
                }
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
        var publicationEntered = new TaskCompletionSource<bool>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        var releasePublication = new TaskCompletionSource<bool>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        Task<HttpResponseMessage>? abandoned = null;
        try
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            AcaciaHttp.BeforeCompletionPublicationForTests = () =>
            {
                publicationEntered.TrySetResult(true);
                releasePublication.Task.GetAwaiter().GetResult();
            };
            Task creation = Task.Run(() =>
            {
                abandoned = AcaciaHttp.GetAsync(
                    new Uri("https://service.example/browser-publication"));
            });
            await publicationEntered.Task.WaitAsync(TimeSpan.FromSeconds(2));

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            releasePublication.TrySetResult(true);
            await creation.WaitAsync(TimeSpan.FromSeconds(2));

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
                new Uri("https://service.example/browser-cancel"));
            await handler.SendEntered.WaitAsync(TimeSpan.FromSeconds(2));

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            await handler.CancellationObserved.WaitAsync(TimeSpan.FromSeconds(2));
            await Task.Delay(50);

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
                new Uri("https://service.example/browser-late"));
            await lateHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(2));

            Assert.Equal(0, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(0, PlayModeRuntime.InvokeExit());
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            AcaciaHttp.Configure(freshClient, previousOptions);
            Task<HttpResponseMessage> fresh = AcaciaHttp.GetAsync(
                new Uri("https://service.example/browser-fresh"));
            await freshHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(2));

            lateHandler.AllowSend();
            await lateResponse.Disposed.WaitAsync(TimeSpan.FromSeconds(2));
            await Task.Delay(50);
            Assert.False(abandoned.IsCompleted);
            Assert.False(fresh.IsCompleted);
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);

            freshHandler.AllowSend();
            using HttpResponseMessage completedFresh = await fresh.WaitAsync(TimeSpan.FromSeconds(2));
            Assert.Same(freshResponse, completedFresh);
            Assert.True(SpinWait.SpinUntil(
                () => AcaciaHttp.ActiveOperationCountForTests == 0,
                TimeSpan.FromSeconds(2)));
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
            _ = await Assert.ThrowsAnyAsync<OperationCanceledException>(
                () => AcaciaHttp.GetAsync(new Uri("https://service.example/unrelated")));
            Assert.True(SpinWait.SpinUntil(
                () => AcaciaHttp.ActiveOperationCountForTests == 0,
                TimeSpan.FromSeconds(5)));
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
        var generationHandler = new GatedHttpHandler(
            new HttpResponseMessage(HttpStatusCode.NoContent));
        using var generationClient = new HttpClient(generationHandler);
        HttpClient previousClient = AcaciaHttp.SwapClient(generationClient);
        var callerHandler = new GatedHttpHandler(
            new HttpResponseMessage(HttpStatusCode.NoContent));
        using var callerClient = new HttpClient(callerHandler);
        using var callerCancellation = new CancellationTokenSource();
        try
        {
            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            Task<HttpResponseMessage> generationRequest = AcaciaHttp.GetAsync(
                new Uri("https://service.example/generation-cancel"));
            await generationHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(5));
            Assert.Equal(0, await Task.Run(PlayModeRuntime.InvokeBeginExit));
            OperationCanceledException generationFailure =
                await Assert.ThrowsAnyAsync<OperationCanceledException>(() => generationRequest);
            Assert.True(generationFailure.CancellationToken.CanBeCanceled);
            Assert.Equal(0, PlayModeRuntime.InvokeExit());

            Assert.Equal(0, PlayModeRuntime.InvokeBeginGeneration());
            AcaciaHttp.Configure(callerClient, previousOptions);
            Task<HttpResponseMessage> callerRequest = AcaciaHttp.GetAsync(
                new Uri("https://service.example/caller-cancel"),
                callerCancellation.Token);
            await callerHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(5));
            callerCancellation.Cancel();
            OperationCanceledException callerFailure =
                await Assert.ThrowsAnyAsync<OperationCanceledException>(() => callerRequest);
            Assert.Equal(callerCancellation.Token, callerFailure.CancellationToken);
            Assert.True(SpinWait.SpinUntil(
                () => AcaciaHttp.ActiveOperationCountForTests == 0,
                TimeSpan.FromSeconds(5)));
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

        await server.StartAsync(new HttpServerOptions
        {
            RequestTimeout = TimeSpan.FromSeconds(10),
        });
        FakeHttpServerBackend backend = Assert.Single(backends);

        HttpBackendResponse expired = await backend.SendAsync(
            "GET",
            "/slow",
            remainingTimeoutMilliseconds: 0);
        HttpBackendResponse capped = await backend.SendAsync(
                "GET",
                "/slow",
                remainingTimeoutMilliseconds: 25)
            .AsTask()
            .WaitAsync(TimeSpan.FromSeconds(2));

        Assert.Equal(504, expired.StatusCode);
        Assert.Equal(504, capped.StatusCode);
        Assert.Equal(1, handlerCalls);
        await server.StopAsync();
    }

    [Fact]
    public async Task WorldRoute_RunsSynchronouslyDuringPump_WithGroupsAndMiddleware()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        var order = new List<string>();
        var queued = new TaskCompletionSource<bool>(TaskCreationOptions.RunContinuationsAsynchronously);
        int worldThreadId = 0;

        server.Use(async (context, next) =>
        {
            _ = context;
            order.Add("server-before");
            HttpResult result = await next(context);
            order.Add("server-after");
            return result;
        });
        HttpRouteGroup api = server.Group("/api");
        api.Use(async (context, next) =>
        {
            order.Add("group-before");
            HttpResult result = await next(context);
            order.Add("group-after");
            return result;
        });
        HttpRoute route = api.MapWorldPost("/players/{playerId}", context =>
        {
            order.Add("handler");
            worldThreadId = Environment.CurrentManagedThreadId;
            Assert.True(context.Request.TryGetQuery("tag", out IReadOnlyList<string>? tags));
            Assert.Equal(new[] { "one", "two" }, tags);
            return HttpResults.Text(context.RouteValue("playerId"));
        });
        route.Use(async (context, next) =>
        {
            order.Add("route-before");
            ValueTask<HttpResult> pending = next(context);
            queued.TrySetResult(true);
            HttpResult result = await pending;
            order.Add("route-after");
            return result;
        });

        await server.StartAsync();
        FakeHttpServerBackend backend = Assert.Single(backends);
        ValueTask<HttpBackendResponse> response = backend.SendAsync(
            "POST",
            "/api/players/player-9",
            queryString: "?tag=one&tag=two",
            execution: HttpBackendExecution.World);

        await queued.Task.WaitAsync(TimeSpan.FromSeconds(5));
        int pumpThreadId = Environment.CurrentManagedThreadId;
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
            order);
        await server.StopAsync();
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
        route.Use(async (context, next) =>
        {
            ValueTask<HttpResult> result = next(context);
            int attempt = Interlocked.Increment(ref enqueued);
            if (attempt == 2)
                bothAttempted.TrySetResult(true);
            else if (attempt == 3)
                thirdAttempted.TrySetResult(true);
            return await result;
        });

        await server.StartAsync(new HttpServerOptions
        {
            MaxPendingWorldRequests = 1,
            MaxConcurrentRequests = 2,
        });
        FakeHttpServerBackend backend = Assert.Single(backends);
        ValueTask<HttpBackendResponse> first = backend.SendAsync(
            "POST", "/mutate", execution: HttpBackendExecution.World);
        ValueTask<HttpBackendResponse> second = backend.SendAsync(
            "POST", "/mutate", execution: HttpBackendExecution.World);

        await bothAttempted.Task.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.Equal(1, server.PumpWorldRequests());
        HttpBackendResponse[] results =
        [
            await first,
            await second,
        ];
        Assert.Equal(new[] { 200, 429 }, results.Select(result => result.StatusCode).Order().ToArray());

        ValueTask<HttpBackendResponse> pending = backend.SendAsync(
            "POST", "/mutate", execution: HttpBackendExecution.World);
        await thirdAttempted.Task.WaitAsync(TimeSpan.FromSeconds(5));
        await server.StopAsync();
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

        await server.StartAsync(new HttpServerOptions
        {
            MaxWorldRequestsPerPump = 8,
            MaxWorldWorkBytesPerPump = 3,
        });
        FakeHttpServerBackend backend = Assert.Single(backends);
        HttpBackendResponse oversized = await backend.SendAsync(
            "POST",
            "/ordered",
            new byte[] { 9, 0, 0, 0 },
            execution: HttpBackendExecution.World);

        Assert.Equal(413, oversized.StatusCode);
        Assert.Empty(order);

        ValueTask<HttpBackendResponse> first = backend.SendAsync(
            "POST",
            "/ordered",
            new byte[] { 1, 0 },
            execution: HttpBackendExecution.World);
        ValueTask<HttpBackendResponse> second = backend.SendAsync(
            "POST",
            "/ordered",
            new byte[] { 2, 0, 0 },
            execution: HttpBackendExecution.World);

        Assert.Equal(1, server.PumpWorldRequests());
        Assert.Equal(new byte[] { 1 }, order);
        Assert.Equal(200, (await first).StatusCode);
        Assert.False(second.IsCompleted);
        Assert.Equal(1, server.PumpWorldRequests());
        Assert.Equal(200, (await second).StatusCode);
        Assert.Equal(new byte[] { 1, 2 }, order);
        await server.StopAsync();
    }
}
