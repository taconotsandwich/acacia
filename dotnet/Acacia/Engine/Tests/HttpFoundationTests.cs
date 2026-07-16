using System.Net;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.Loader;
using System.Text;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("Acacia HTTP")]
public sealed class HttpFoundationTests
{
    private const string CollectibleFixtureSource = """
        using Acacia.Engine;
        using System;
        using System.Net;
        using System.Net.Http;
        using System.Text;
        using System.Text.Json;
        using System.Text.Json.Serialization;
        using System.Text.Json.Serialization.Metadata;
        using System.Threading;
        using System.Threading.Tasks;

        public sealed class CollectibleResolver : DefaultJsonTypeInfoResolver
        {
        }

        public sealed class CollectibleHandler : HttpMessageHandler
        {
            protected override Task<HttpResponseMessage> SendAsync(
                HttpRequestMessage request,
                CancellationToken cancellationToken)
            {
                _ = request;
                cancellationToken.ThrowIfCancellationRequested();
                return Task.FromResult(new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("gameplay", Encoding.UTF8, "text/plain"),
                });
            }
        }

        public sealed class CollectibleRequest
        {
            public CollectibleRequest(string value)
            {
                Value = value;
            }

            public string Value { get; }
        }

        public sealed class CollectibleRequestConverter : JsonConverter<CollectibleRequest>
        {
            public override CollectibleRequest Read(
                ref Utf8JsonReader reader,
                Type typeToConvert,
                JsonSerializerOptions options)
            {
                _ = typeToConvert;
                _ = options;
                using JsonDocument document = JsonDocument.ParseValue(ref reader);
                string value = document.RootElement.GetProperty("Value").GetString()
                    ?? throw new JsonException("Collectible request value is missing.");
                return new CollectibleRequest(value);
            }

            public override void Write(
                Utf8JsonWriter writer,
                CollectibleRequest value,
                JsonSerializerOptions options)
            {
                _ = options;
                writer.WriteStartObject();
                writer.WriteString("Value", value.Value);
                writer.WriteEndObject();
            }
        }

        public sealed class CollectibleRequestResolver : IJsonTypeInfoResolver
        {
            private readonly CollectibleRequestConverter _converter = new();

            public JsonTypeInfo? GetTypeInfo(Type type, JsonSerializerOptions options)
            {
                if (type != typeof(CollectibleRequest))
                    return null;
                JsonTypeInfo<CollectibleRequest> info =
                    JsonMetadataServices.CreateValueInfo<CollectibleRequest>(options, _converter);
                info.OriginatingResolver = this;
                return info;
            }
        }

        public sealed class CollectibleGatedHandler : HttpMessageHandler
        {
            private readonly TaskCompletionSource<bool> _entered = new(
                TaskCreationOptions.RunContinuationsAsynchronously);
            private readonly TaskCompletionSource<bool> _release = new(
                TaskCreationOptions.RunContinuationsAsynchronously);

            public Task Entered => _entered.Task;

            public void Release() => _release.TrySetResult(true);

            protected override async Task<HttpResponseMessage> SendAsync(
                HttpRequestMessage request,
                CancellationToken cancellationToken)
            {
                _ = request;
                _ = cancellationToken;
                _entered.TrySetResult(true);
                await _release.Task.ConfigureAwait(false);
                return new HttpResponseMessage(HttpStatusCode.NoContent);
            }
        }

        public static class CollectibleHttpFixture
        {
            private static CollectibleGatedHandler? s_gatedHandler;
            private static CollectibleRequestResolver? s_requestResolver;

            public static void Register<T>(JsonTypeInfo<T> typeInfo) =>
                HttpTypeRegistry.Register(typeInfo);

            public static void ConfigureDefaultOptions() =>
                AcaciaHttp.DefaultOptions = new AcaciaHttpOptions
                {
                    MaxResponseBodyBytes = 1_111,
                };

            public static void ConfigureClient() =>
                AcaciaHttp.Configure(new HttpClient(new CollectibleHandler()));

            public static void ConfigureClientAndOptions() =>
                AcaciaHttp.Configure(
                    new HttpClient(new CollectibleHandler()),
                    new AcaciaHttpOptions { MaxResponseBodyBytes = 2_222 });

            public static void ConfigureDelayedTypedRequest()
            {
                s_requestResolver = new CollectibleRequestResolver();
                var options = new JsonSerializerOptions { TypeInfoResolver = s_requestResolver };
                HttpTypeRegistry.Register(
                    (JsonTypeInfo<CollectibleRequest>)options.GetTypeInfo(typeof(CollectibleRequest)));
                s_gatedHandler = new CollectibleGatedHandler();
                AcaciaHttp.Configure(new HttpClient(s_gatedHandler));
            }

            public static Task<HttpResponseMessage> StartDelayedTypedRequest() =>
                AcaciaHttp.PostAsync(
                    new Uri("https://service.example/collectible"),
                    new CollectibleRequest("gameplay"));

            public static Task WaitForDelayedRequest() => s_gatedHandler!.Entered;

            public static void ReleaseDelayedRequest() => s_gatedHandler?.Release();

            public static WeakReference HandlerReference() => new(s_gatedHandler);

            public static WeakReference ResolverReference() => new(s_requestResolver);

            public static void DropDelayedReferences()
            {
                s_gatedHandler = null;
                s_requestResolver = null;
            }
        }
        """;

    private static readonly Lazy<byte[]> s_collectibleFixtureAssembly = new(
        CompileCollectibleFixture);

    [Fact]
    public void GeneratedJsonContext_IsRegisteredWithoutReflectionFallback()
    {
        JsonTypeInfo<HttpClientRequestDto> actual = HttpTypeRegistry.Get<HttpClientRequestDto>();
        JsonTypeInfo? expected = HttpFoundationJsonContext.Default.GetTypeInfo(typeof(HttpClientRequestDto));

        Assert.Same(expected, actual);
        Assert.Throws<InvalidOperationException>(() => HttpTypeRegistry.Get<HttpUnregisteredDto>());
        Assert.Throws<InvalidOperationException>(() => HttpResults.Json(new HttpUnregisteredDto()));
    }

    [Fact]
    public void GameplayJsonScope_ReleasesMetadataAndItsCollectibleContext()
    {
        Assert.False(HttpTypeRegistry.TryGet<HttpGameplayScopedDto>(out _));

        (WeakReference context, WeakReference resolver) =
            CreateAndReleaseGameplayJsonScope();
        Collect(context, resolver);

        Assert.False(context.IsAlive);
        Assert.False(resolver.IsAlive);
        Assert.Equal(0, HttpTypeRegistry.ActiveGameplayRegistrationCount);
        Assert.False(HttpTypeRegistry.TryGet<HttpGameplayScopedDto>(out _));
    }

    [Fact]
    public void GameplayHttpConfiguration_OptimizedWrappersRestoreHostAndReleaseCollectibleClient()
    {
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        using var hostClient = new HttpClient(new TextHttpHandler("host"));
        HttpClient previousClient = AcaciaHttp.SwapClient(hostClient);
        try
        {
            WeakReference context = ConfigureAndReleaseGameplayHttpClient();
            Assert.Same(previousOptions, AcaciaHttp.DefaultOptions);
            Collect(context);

            Assert.False(context.IsAlive);
            Assert.Equal(0, HttpTypeRegistry.ActiveGameplayRegistrationCount);
        }
        finally
        {
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public void GameplayTypedOutbound_DrainsBeforeCollectiblePipelineIsReleased()
    {
        (WeakReference context, WeakReference task, WeakReference handler, WeakReference resolver) =
            RunCollectibleTypedOutboundGeneration();
        Collect(task, handler, resolver, context);

        Assert.False(task.IsAlive);
        Assert.False(handler.IsAlive);
        Assert.False(resolver.IsAlive);
        Assert.False(context.IsAlive);
        Assert.Equal(0, HttpTypeRegistry.ActiveGameplayRegistrationCount);
        Assert.Equal(0, AcaciaHttp.ActiveOperationCountForTests);
    }

    [Fact]
    public void HttpResult_RejectsResponsesTheNativeTransportCannotSend()
    {
        Assert.Throws<ArgumentOutOfRangeException>(() => new HttpResult(199));
        Assert.Throws<ArgumentException>(() => new HttpResult(204, "body"u8.ToArray()));
        Assert.Throws<ArgumentException>(() => new HttpResult(
            200,
            headers: Headers("Content-Length", "7")));
        Assert.Throws<ArgumentException>(() => new HttpResult(
            200,
            headers: Headers("Connection", "close")));
        Assert.Throws<ArgumentException>(() => new HttpResult(
            200,
            headers: Headers("bad header", "value")));
        Assert.Throws<ArgumentException>(() => new HttpResult(
            200,
            headers: Headers("x-test", "bad\u0001value")));
        Assert.Equal(204, HttpResults.NoContent().StatusCode);
    }

    [Fact]
    public async Task AcaciaHttp_PostAsync_UsesGeneratedRequestAndResponseMetadata()
    {
        var handler = new RecordingHttpHandler(
            new HttpResponseMessage(HttpStatusCode.OK)
            {
                Content = new StringContent("{\"message\":\"accepted\"}", Encoding.UTF8, "application/json"),
            });
        using var client = new HttpClient(handler);
        HttpClient previous = AcaciaHttp.SwapClient(client);

        try
        {
            HttpClientResponseDto? response = await AcaciaHttp.PostAsync<HttpClientRequestDto, HttpClientResponseDto>(
                new Uri("https://service.example/v1/sessions"),
                new HttpClientRequestDto("player-7"));

            Assert.NotNull(response);
            Assert.Equal("accepted", response.Message);
            Assert.Equal(HttpMethod.Post, handler.Method);
            Assert.Equal("application/json", handler.ContentType);
            Assert.Equal("{\"playerId\":\"player-7\"}", handler.Body);
        }
        finally
        {
            AcaciaHttp.Configure(previous);
        }
    }

    [Fact]
    public async Task AcaciaHttp_RawGetMatchesTheCommonVerbSurface()
    {
        var handler = new RecordingHttpHandler(new HttpResponseMessage(HttpStatusCode.NoContent));
        using var client = new HttpClient(handler);
        HttpClient previous = AcaciaHttp.SwapClient(client);

        try
        {
            using HttpResponseMessage response = await AcaciaHttp.GetAsync(
                "https://service.example/v1/status");

            Assert.Equal(HttpStatusCode.NoContent, response.StatusCode);
            Assert.Equal(HttpMethod.Get, handler.Method);
        }
        finally
        {
            AcaciaHttp.Configure(previous);
        }
    }

    [Fact]
    public async Task ServiceHandler_IsInvokedOnAWorkerThread()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        int handlerThreadId = 0;
        bool handlerWasThreadPoolThread = false;
        server.MapGet("/work", (context, cancellationToken) =>
        {
            _ = context;
            _ = cancellationToken;
            handlerThreadId = Environment.CurrentManagedThreadId;
            handlerWasThreadPoolThread = Thread.CurrentThread.IsThreadPoolThread;
            return ValueTask.FromResult(HttpResults.Ok());
        });

        await server.StartAsync();
        FakeHttpServerBackend backend = Assert.Single(backends);
        var completed = new TaskCompletionSource<(int DispatchThreadId, HttpBackendResponse Response)>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        var dispatchThread = new Thread(() =>
        {
            try
            {
                int dispatchThreadId = Environment.CurrentManagedThreadId;
                HttpBackendResponse response = backend.SendAsync("GET", "/work")
                    .AsTask()
                    .GetAwaiter()
                    .GetResult();
                completed.TrySetResult((dispatchThreadId, response));
            }
            catch (Exception exception)
            {
                completed.TrySetException(exception);
            }
        });

        dispatchThread.Start();
        (int callerThreadId, HttpBackendResponse result) = await completed.Task.WaitAsync(TimeSpan.FromSeconds(5));
        dispatchThread.Join();

        Assert.Equal(200, result.StatusCode);
        Assert.True(handlerWasThreadPoolThread);
        Assert.NotEqual(callerThreadId, handlerThreadId);
        await server.StopAsync();
    }

    [Fact]
    public async Task TypedRoute_UsesGeneratedJsonAndInjectedServices()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        server.MapPost<HttpClientRequestDto, HttpClientResponseDto>(
            "/sessions",
            (request, context) => new HttpClientResponseDto(
                context.GetRequiredService<HttpTestService>().Prefix + request.PlayerId));

        await server.StartAsync(new HttpServerOptions
        {
            Services = new SingleServiceProvider(new HttpTestService("accepted:")),
        });
        FakeHttpServerBackend backend = Assert.Single(backends);
        IReadOnlyDictionary<string, IReadOnlyList<string>> jsonHeaders = Headers(
            "Content-Type",
            "application/json; charset=utf-8");

        HttpBackendResponse valid = await backend.SendAsync(
            "POST",
            "/sessions",
            "{\"playerId\":\"player-7\"}"u8.ToArray(),
            headers: jsonHeaders);
        HttpBackendResponse unsupported = await backend.SendAsync(
            "POST",
            "/sessions",
            "{}"u8.ToArray());
        HttpBackendResponse invalid = await backend.SendAsync(
            "POST",
            "/sessions",
            "{"u8.ToArray(),
            headers: jsonHeaders);

        Assert.Equal(200, valid.StatusCode);
        Assert.Equal("{\"message\":\"accepted:player-7\"}", Encoding.UTF8.GetString(valid.Body.Span));
        Assert.Equal(415, unsupported.StatusCode);
        Assert.Equal(400, invalid.StatusCode);
        await server.StopAsync();
    }

    [Fact]
    public async Task Routes_StrictlyDecodePercentEncodedUnicode()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        server.MapGet("/café/{name}", context => HttpResults.Text(context.RouteValue("name")));

        await server.StartAsync();
        FakeHttpServerBackend backend = Assert.Single(backends);
        HttpBackendResponse valid = await backend.SendAsync("GET", "/caf%C3%A9/Jos%c3%a9");
        HttpBackendResponse malformed = await backend.SendAsync("GET", "/caf%C3%A9/%ZZ");
        HttpBackendResponse malformedQuery = await backend.SendAsync(
            "GET",
            "/caf%C3%A9/Jos%C3%A9",
            queryString: "?name=%ZZ");
        HttpBackendResponse repeatedSlash = await backend.SendAsync("GET", "//caf%C3%A9/Jos%C3%A9");
        HttpBackendResponse trailingSlash = await backend.SendAsync("GET", "/caf%C3%A9/Jos%C3%A9/");

        Assert.Equal(200, valid.StatusCode);
        Assert.Equal("José", Encoding.UTF8.GetString(valid.Body.Span));
        Assert.Equal(400, malformed.StatusCode);
        Assert.Equal(400, malformedQuery.StatusCode);
        Assert.Equal(400, repeatedSlash.StatusCode);
        Assert.Equal(400, trailingSlash.StatusCode);
        await server.StopAsync();
    }

    [Fact]
    public async Task AcaciaHttp_EnforcesRequestResponseAndTimeoutBounds()
    {
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        HttpClient previousClient = AcaciaHttp.SwapClient(new HttpClient(new RecordingHttpHandler(
            new HttpResponseMessage(HttpStatusCode.OK)
            {
                Content = new ByteArrayContent(new byte[5]),
            })));
        try
        {
            AcaciaHttp.DefaultOptions = new AcaciaHttpOptions
            {
                MaxRequestBodyBytes = 4,
                MaxResponseBodyBytes = 4,
                RequestTimeout = TimeSpan.FromSeconds(1),
            };

            AcaciaHttpException requestError = await Assert.ThrowsAsync<AcaciaHttpException>(async () =>
                await AcaciaHttp.PostAsync<HttpClientRequestDto, HttpClientResponseDto>(
                    new Uri("https://service.example/request"),
                    new HttpClientRequestDto("player-7")));
            Assert.Equal(AcaciaHttpError.RequestTooLarge, requestError.Error);

            AcaciaHttp.DefaultOptions = AcaciaHttp.DefaultOptions with { MaxRequestBodyBytes = 1024 };
            AcaciaHttpException responseError = await Assert.ThrowsAsync<AcaciaHttpException>(async () =>
                await AcaciaHttp.GetAsync<HttpClientResponseDto>(
                    new Uri("https://service.example/response")));
            Assert.Equal(AcaciaHttpError.ResponseTooLarge, responseError.Error);

            using var timeoutClient = new HttpClient(new WaitingHttpHandler());
            AcaciaHttp.Configure(
                timeoutClient,
                AcaciaHttp.DefaultOptions with { RequestTimeout = TimeSpan.FromMilliseconds(20) });
            AcaciaHttpException timeoutError = await Assert.ThrowsAsync<AcaciaHttpException>(async () =>
                await AcaciaHttp.GetAsync<HttpClientResponseDto>(
                    new Uri("https://service.example/timeout")));
            Assert.Equal(AcaciaHttpError.Timeout, timeoutError.Error);
        }
        finally
        {
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public async Task AcaciaHttp_RawSendEnforcesBodyBoundsAndTimeout()
    {
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        var recordingHandler = new RecordingHttpHandler(new HttpResponseMessage(HttpStatusCode.OK));
        using var boundedClient = new HttpClient(recordingHandler);
        HttpClient previousClient = AcaciaHttp.SwapClient(boundedClient);
        try
        {
            AcaciaHttp.DefaultOptions = new AcaciaHttpOptions
            {
                MaxRequestBodyBytes = 4,
                MaxResponseBodyBytes = 4,
                RequestTimeout = TimeSpan.FromSeconds(1),
            };
            using var oversizedRequest = new HttpRequestMessage(
                HttpMethod.Post,
                "https://service.example/request")
            {
                Content = new UnknownLengthHttpContent(new byte[5]),
            };

            AcaciaHttpException requestError = await Assert.ThrowsAsync<AcaciaHttpException>(
                () => AcaciaHttp.SendAsync(oversizedRequest));
            Assert.Equal(AcaciaHttpError.RequestTooLarge, requestError.Error);
            Assert.Equal(0, recordingHandler.SendCalls);

            var responseHandler = new RecordingHttpHandler(new HttpResponseMessage(HttpStatusCode.OK)
            {
                Content = new ByteArrayContent(new byte[5]),
            });
            using var responseClient = new HttpClient(responseHandler);
            AcaciaHttp.Configure(responseClient, AcaciaHttp.DefaultOptions);
            using var responseRequest = new HttpRequestMessage(
                HttpMethod.Get,
                "https://service.example/response");
            AcaciaHttpException responseError = await Assert.ThrowsAsync<AcaciaHttpException>(
                () => AcaciaHttp.SendAsync(responseRequest));
            Assert.Equal(AcaciaHttpError.ResponseTooLarge, responseError.Error);

            using var timeoutClient = new HttpClient(new WaitingHttpHandler());
            AcaciaHttp.Configure(
                timeoutClient,
                AcaciaHttp.DefaultOptions with { RequestTimeout = TimeSpan.FromMilliseconds(20) });
            using var timeoutRequest = new HttpRequestMessage(
                HttpMethod.Get,
                "https://service.example/timeout");
            AcaciaHttpException timeoutError = await Assert.ThrowsAsync<AcaciaHttpException>(
                () => AcaciaHttp.SendAsync(timeoutRequest));
            Assert.Equal(AcaciaHttpError.Timeout, timeoutError.Error);
        }
        finally
        {
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

    [Fact]
    public async Task AcaciaHttp_SendUsesOneAtomicClientAndOptionsSnapshot()
    {
        AcaciaHttpOptions previousOptions = AcaciaHttp.DefaultOptions;
        var gatedHandler = new GatedHttpHandler(new HttpResponseMessage(HttpStatusCode.OK)
        {
            Content = new ByteArrayContent(new byte[4]),
        });
        using var originalClient = new HttpClient(gatedHandler);
        HttpClient previousClient = AcaciaHttp.SwapClient(originalClient);
        using var replacementClient = new HttpClient(new WaitingHttpHandler());
        try
        {
            AcaciaHttp.DefaultOptions = new AcaciaHttpOptions
            {
                MaxRequestBodyBytes = 4,
                MaxResponseBodyBytes = 4,
                RequestTimeout = TimeSpan.FromSeconds(2),
            };
            using var request = new HttpRequestMessage(
                HttpMethod.Get,
                "https://service.example/snapshot");
            Task<HttpResponseMessage> pending = AcaciaHttp.SendAsync(request);
            await gatedHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(5));

            AcaciaHttp.Configure(replacementClient, new AcaciaHttpOptions
            {
                MaxRequestBodyBytes = 1,
                MaxResponseBodyBytes = 1,
                RequestTimeout = TimeSpan.FromMilliseconds(20),
            });
            gatedHandler.AllowSend();

            using HttpResponseMessage response = await pending.WaitAsync(TimeSpan.FromSeconds(2));
            Assert.Equal(4, (await response.Content.ReadAsByteArrayAsync()).Length);
        }
        finally
        {
            gatedHandler.AllowSend();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }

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

    [Fact]
    public async Task FailedStop_RetainsBackendAndCanBeRetried()
    {
        var backend = new FakeHttpServerBackend(9201, stopFailures: 1);
        await using var server = new HttpServer(() => backend);
        server.MapGet("/ready", _ => HttpResults.Ok());
        await server.StartAsync();

        await Assert.ThrowsAsync<TimeoutException>(() => server.StopAsync().AsTask());
        Assert.Equal(HttpServerState.Stopping, server.State);
        Assert.NotNull(server.Status.Binding);
        Assert.False(backend.Stopped);
        Assert.Equal(1, backend.StopCalls);

        await server.StopAsync();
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
        await server.StartAsync();

        Task firstDispose = server.DisposeAsync().AsTask();
        await backend.StopEntered.WaitAsync(TimeSpan.FromSeconds(5));

        Task secondDispose = server.DisposeAsync().AsTask();
        Task restart = server.StartAsync().AsTask();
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
        await server.StartAsync();

        await server.DisposeAsync();

        Assert.False(HttpServer.IsTrackedForPlayExitForTests(server));
        Assert.NotSame(retiredRoot, server.Routes);
        Assert.Throws<ObjectDisposedException>(
            () => retiredRoute.Use((context, next) => next(context)));
        Assert.Equal(1, backend.StopCalls);
    }

    [Fact]
    public async Task AdministrativePlayExit_DoesNotWaitForAnActiveLifecycleOperation()
    {
        var backend = new BlockingStopHttpServerBackend();
        await using var server = new HttpServer(() => backend);
        server.MapGet("/ready", _ => HttpResults.Ok());
        await server.StartAsync();

        Task stop = server.StopAsync().AsTask();
        await backend.StopEntered.WaitAsync(TimeSpan.FromSeconds(5));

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
        await server.StartAsync();

        await Assert.ThrowsAsync<TimeoutException>(() => server.DisposeAsync().AsTask());
        Assert.Equal(HttpServerState.Stopping, server.State);
        Assert.True(HttpServer.IsTrackedForPlayExitForTests(server));
        Assert.Throws<InvalidOperationException>(() => server.Start());

        await server.DisposeAsync();

        Assert.Equal(HttpServerState.Stopped, server.State);
        Assert.False(HttpServer.IsTrackedForPlayExitForTests(server));
        Assert.Equal(2, backend.StopCalls);
        await Assert.ThrowsAsync<ObjectDisposedException>(() => server.StartAsync().AsTask());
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

        await server.StartAsync();
        FakeHttpServerBackend backend = Assert.Single(backends);
        Assert.Equal(200, (await backend.SendAsync("GET", "/service-stop")).StatusCode);

        ValueTask<HttpBackendResponse> worldResponse = backend.SendAsync(
            "GET",
            "/world-stop",
            execution: HttpBackendExecution.World);
        Assert.Equal(1, server.PumpWorldRequests());
        Assert.Equal(200, (await worldResponse).StatusCode);

        Assert.IsType<InvalidOperationException>(serviceFailure);
        Assert.IsType<InvalidOperationException>(worldFailure);
        Assert.Equal(HttpServerState.Running, server.State);
        Assert.False(backend.Stopped);
        await server.StopAsync();
        Assert.Equal(HttpServerState.Stopped, server.State);
    }

    [Fact]
    public async Task FatalServiceDispatch_IsNotConvertedIntoAnHttpResponse()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        server.MapGet("/fatal", _ => throw new ScriptDispatchFatalException("fatal dispatch"));

        await server.StartAsync();

        await Assert.ThrowsAsync<ScriptDispatchFatalException>(
            () => backends[0].SendAsync("GET", "/fatal").AsTask());
        await server.StopAsync();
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

        await server.StartAsync(new HttpServerOptions { Port = 0 });
        Assert.Equal(HttpServerState.Running, server.State);
        Assert.Equal((ushort)9101, server.Status.Binding?.Port);
        Assert.False(server.IsReady);
        server.SetReady(true);
        Assert.True(server.IsReady);
        Assert.True(backends[0].Ready);
        Assert.Equal(1UL, server.Stats.Generation);
        Assert.Throws<InvalidOperationException>(() => server.MapGet(
            "/late",
            context =>
            {
                _ = context;
                return HttpResults.Ok();
            }));
        Assert.Equal(200, (await backends[0].SendAsync("GET", "/health")).StatusCode);

        await server.StopAsync();
        Assert.Equal(HttpServerState.Stopped, server.State);
        await server.StartAsync(new HttpServerOptions { Port = 0 });

        Assert.Equal(2, backends.Count);
        Assert.True(backends[0].Stopped);
        Assert.Equal((ushort)9102, server.Status.Binding?.Port);
        Assert.Equal(200, (await backends[1].SendAsync("GET", "/health")).StatusCode);
        Assert.Equal(405, (await backends[1].SendAsync("POST", "/health")).StatusCode);
        Assert.Equal(404, (await backends[1].SendAsync("GET", "/missing")).StatusCode);
        await server.StopAsync();
    }

    [Fact]
    public async Task GameplayRouteReset_RetiresOldHandlesAndAllowsCleanRegistration()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        HttpRoute retiredRoute = server.MapGet("/generation", _ => HttpResults.Text("old"));
        HttpRouteGroup retiredGroup = server.Group("/old");

        await server.StartAsync();
        await server.StopAndResetGameplayRoutesAsync();

        Assert.True(backends[0].Stopped);
        Assert.Throws<InvalidOperationException>(() => retiredRoute.Use((context, next) => next(context)));
        Assert.Throws<InvalidOperationException>(() => retiredGroup.MapGet("/late", _ => HttpResults.Ok()));

        server.MapGet("/generation", _ => HttpResults.Text("new"));
        await server.StartAsync();
        HttpBackendResponse response = await backends[1].SendAsync("GET", "/generation");

        Assert.Equal(200, response.StatusCode);
        Assert.Equal("new", Encoding.UTF8.GetString(response.Body.Span));
        await server.StopAsync();
    }

    [Fact]
    public async Task AdministrativePlayExit_AbandonsWithoutNormalStopAndRetiresRoutes()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        HttpRoute retiredRoute = server.MapGet("/generation", _ => HttpResults.Text("old"));

        await server.StartAsync();

        Assert.True(server.ResetForPlayExit());
        Assert.Equal(HttpServerState.Stopped, server.State);
        Assert.Null(server.Status.Binding);
        Assert.Equal(0, backends[0].StopCalls);
        Assert.Equal(1, backends[0].AbandonCalls);
        Assert.Throws<InvalidOperationException>(() => retiredRoute.Use((context, next) => next(context)));

        server.MapGet("/generation", _ => HttpResults.Text("new"));
        await server.StartAsync();
        HttpBackendResponse response = await backends[1].SendAsync("GET", "/generation");

        Assert.Equal(200, response.StatusCode);
        Assert.Equal("new", Encoding.UTF8.GetString(response.Body.Span));
        await server.StopAsync();
    }

    [Fact]
    public async Task AdministrativePlayExit_ResetAllIncludesCustomServerInstances()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var customServer = CreateServer(backends);
        HttpRoute retiredRoute = customServer.MapGet("/custom", _ => HttpResults.Ok());
        await customServer.StartAsync();

        Assert.True(HttpServer.ResetAllForPlayExit());

        Assert.Equal(HttpServerState.Stopped, customServer.State);
        Assert.Equal(1, backends[0].AbandonCalls);
        Assert.Equal(0, backends[0].StopCalls);
        Assert.Throws<InvalidOperationException>(
            () => retiredRoute.Use((context, next) => next(context)));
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
            using CancellationTokenRegistration registration = cancellationToken.Register(
                () => Interlocked.Increment(ref cancellationCallbacks));
            entered.TrySetResult(true);
            await release.Task.ConfigureAwait(false);
            return HttpResults.Ok();
        });

        await server.StartAsync();
        ValueTask<HttpBackendResponse> pending = backends[0].SendAsync("GET", "/hold");
        await entered.Task.WaitAsync(TimeSpan.FromSeconds(5));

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
                await Task.Delay(10);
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
        var continuationEntered = new TaskCompletionSource<bool>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        var releaseContinuation = new TaskCompletionSource<bool>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        int handlerCalls = 0;
        HttpRoute route = server.MapWorldGet("/hold", _ =>
        {
            Interlocked.Increment(ref handlerCalls);
            return HttpResults.Ok();
        });
        route.Use(async (context, next) =>
        {
            _ = context;
            ValueTask<HttpResult> pending = next(context);
            enqueued.TrySetResult(true);
            HttpResult result = await pending;
            continuationEntered.TrySetResult(true);
            await releaseContinuation.Task.ConfigureAwait(false);
            return result;
        });

        await server.StartAsync();
        ValueTask<HttpBackendResponse> response = backends[0].SendAsync(
            "GET",
            "/hold",
            execution: HttpBackendExecution.World);
        await enqueued.Task.WaitAsync(TimeSpan.FromSeconds(5));

        Assert.False(server.ResetForPlayExit());
        await continuationEntered.Task.WaitAsync(TimeSpan.FromSeconds(5));
        Assert.Equal(0, Volatile.Read(ref handlerCalls));

        releaseContinuation.TrySetResult(true);
        Assert.Equal(503, (await response).StatusCode);

        bool reset = false;
        for (int attempt = 0; attempt < 20 && !reset; attempt++)
        {
            reset = server.ResetForPlayExit();
            if (!reset)
                await Task.Delay(10);
        }

        Assert.True(reset);
        Assert.Equal(0, Volatile.Read(ref handlerCalls));
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static (
        WeakReference Context,
        WeakReference Task,
        WeakReference Handler,
        WeakReference Resolver)
        RunCollectibleTypedOutboundGeneration()
    {
        PlayModeRuntime.ResetManagedPlayForTests();
        TimeSpan previousDrainTimeout = AcaciaHttp.PlayExitDrainTimeoutForTests;
        var context = new HttpFixtureLoadContext("HttpCollectibleOutboundGenerationTest");
        Assembly fixture = LoadCollectibleFixture(context);
        Type fixtureType = fixture.GetType("CollectibleHttpFixture", throwOnError: true)!;
        MethodInfo configure = fixtureType.GetMethod(
            "ConfigureDelayedTypedRequest",
            BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo start = fixtureType.GetMethod(
            "StartDelayedTypedRequest",
            BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo wait = fixtureType.GetMethod(
            "WaitForDelayedRequest",
            BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo release = fixtureType.GetMethod(
            "ReleaseDelayedRequest",
            BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo handlerReference = fixtureType.GetMethod(
            "HandlerReference",
            BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo resolverReference = fixtureType.GetMethod(
            "ResolverReference",
            BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo dropReferences = fixtureType.GetMethod(
            "DropDelayedReferences",
            BindingFlags.Public | BindingFlags.Static)!;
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
            ((Task)wait.Invoke(null, null)!).WaitAsync(TimeSpan.FromSeconds(5))
                .GetAwaiter()
                .GetResult();

            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);
            Assert.Equal(-1, PlayModeRuntime.InvokeBeginExit());
            Assert.Equal(1, AcaciaHttp.ActiveOperationCountForTests);
            Assert.True(contextReference.IsAlive);
            Assert.True(handler.IsAlive);
            Assert.True(resolver.IsAlive);

            _ = release.Invoke(null, null);
            task = AssertCanceledAndReleaseTaskReference(ref pending);
            Assert.True(SpinWait.SpinUntil(
                () => AcaciaHttp.ActiveOperationCountForTests == 0,
                TimeSpan.FromSeconds(5)));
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
                    using HttpResponseMessage response = pending.WaitAsync(TimeSpan.FromSeconds(5))
                        .GetAwaiter()
                        .GetResult();
                }
                catch
                {
                }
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
    private static WeakReference AssertCanceledAndReleaseTaskReference(
        ref Task<HttpResponseMessage>? pending)
    {
        Task<HttpResponseMessage> task = pending
            ?? throw new InvalidOperationException("The collectible HTTP request was not started.");
        var reference = new WeakReference(task);
        try
        {
            long deadline = Environment.TickCount64 + 5_000;
            var spinner = new SpinWait();
            while (!task.IsCompleted && Environment.TickCount64 < deadline)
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
    private static (WeakReference Context, WeakReference Resolver)
        CreateAndReleaseGameplayJsonScope()
    {
        var context = new HttpFixtureLoadContext("HttpGameplayJsonScopeTest");
        Assembly fixture = LoadCollectibleFixture(context);
        Type resolverType = fixture.GetType("CollectibleResolver", throwOnError: true)!;
        var resolver = (IJsonTypeInfoResolver)Activator.CreateInstance(resolverType)!;
        var options = new JsonSerializerOptions { TypeInfoResolver = resolver };
        var typeInfo = (JsonTypeInfo<HttpGameplayScopedDto>)options.GetTypeInfo(
            typeof(HttpGameplayScopedDto));
        Assert.Same(resolver, typeInfo.OriginatingResolver);
        MethodInfo register = fixture.GetType("CollectibleHttpFixture", throwOnError: true)!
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
            TargetInvocationException rejected = Assert.Throws<TargetInvocationException>(
                () => register.Invoke(null, new object?[] { typeInfo }));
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

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference ConfigureAndReleaseGameplayHttpClient()
    {
        var context = new HttpFixtureLoadContext("HttpGameplayClientScopeTest");
        Assembly fixture = LoadCollectibleFixture(context);
        Type fixtureType = fixture.GetType("CollectibleHttpFixture", throwOnError: true)!;
        MethodInfo configureDefaultOptions = fixtureType.GetMethod(
            "ConfigureDefaultOptions",
            BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo configureClient = fixtureType.GetMethod(
            "ConfigureClient",
            BindingFlags.Public | BindingFlags.Static)!;
        MethodInfo configureClientAndOptions = fixtureType.GetMethod(
            "ConfigureClientAndOptions",
            BindingFlags.Public | BindingFlags.Static)!;
        var contextReference = new WeakReference(context);
        bool scopeActive = false;
        try
        {
            HttpTypeRegistry.BeginGameplayScope(context);
            scopeActive = true;
            _ = configureDefaultOptions.Invoke(null, null);
            _ = configureClient.Invoke(null, null);
            _ = configureClientAndOptions.Invoke(null, null);
            Assert.Equal("gameplay", ReadCurrentHttpBody());
            Assert.Equal(2_222, AcaciaHttp.DefaultOptions.MaxResponseBodyBytes);

            HttpTypeRegistry.EndGameplayScope(context);
            scopeActive = false;
            Assert.Equal("host", ReadCurrentHttpBody());
        }
        finally
        {
            if (scopeActive)
                HttpTypeRegistry.EndGameplayScope(context);
            context.Unload();
        }
        return contextReference;
    }

    private static Assembly LoadCollectibleFixture(HttpFixtureLoadContext context)
    {
        using var assembly = new MemoryStream(s_collectibleFixtureAssembly.Value, writable: false);
        return context.LoadFromStream(assembly);
    }

    private static byte[] CompileCollectibleFixture()
    {
        string? trustedPlatformAssemblies =
            (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        if (string.IsNullOrWhiteSpace(trustedPlatformAssemblies))
            throw new InvalidOperationException("Trusted platform assemblies are unavailable.");

        List<MetadataReference> references = trustedPlatformAssemblies
            .Split(Path.PathSeparator)
            .Select(path => MetadataReference.CreateFromFile(path))
            .ToList<MetadataReference>();
        references.Add(MetadataReference.CreateFromFile(typeof(AcaciaHttp).Assembly.Location));
        SyntaxTree syntaxTree = CSharpSyntaxTree.ParseText(
            CollectibleFixtureSource,
            new CSharpParseOptions(LanguageVersion.Latest));
        CSharpCompilation compilation = CSharpCompilation.Create(
            "Acacia.Http.CollectibleFixture",
            new[] { syntaxTree },
            references,
            new CSharpCompilationOptions(
                OutputKind.DynamicallyLinkedLibrary,
                optimizationLevel: OptimizationLevel.Release));
        using var assembly = new MemoryStream();
        var result = compilation.Emit(assembly);
        if (!result.Success)
        {
            string errors = string.Join(
                Environment.NewLine,
                result.Diagnostics.Where(diagnostic => diagnostic.Severity == DiagnosticSeverity.Error));
            throw new InvalidOperationException($"Collectible HTTP fixture compilation failed:{Environment.NewLine}{errors}");
        }
        return assembly.ToArray();
    }

    private static string ReadCurrentHttpBody()
    {
        using HttpResponseMessage response = AcaciaHttp.GetAsync("https://service.example/scope")
            .GetAwaiter()
            .GetResult();
        return response.Content.ReadAsStringAsync().GetAwaiter().GetResult();
    }

    private static void Collect(params WeakReference[] references)
    {
        for (int attempt = 0; attempt < 20 && references.Any(reference => reference.IsAlive); attempt++)
        {
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
        }
    }

    private static HttpServer CreateServer(List<FakeHttpServerBackend> backends)
    {
        return new HttpServer(() =>
        {
            var backend = new FakeHttpServerBackend((ushort)(9101 + backends.Count));
            backends.Add(backend);
            return backend;
        });
    }

    private sealed class FakeHttpServerBackend : IHttpServerBackend
    {
        private readonly ushort _boundPort;
        private int _stopFailures;
        private HttpBackendDispatcher? _dispatcher;

        internal FakeHttpServerBackend(ushort boundPort, int stopFailures = 0)
        {
            _boundPort = boundPort;
            _stopFailures = stopFailures;
        }

        internal bool Stopped { get; private set; }
        internal bool Ready { get; private set; }
        internal int StopCalls { get; private set; }
        internal int AbandonCalls { get; private set; }

        public ValueTask<HttpBackendBinding> StartAsync(
            HttpServerOptions options,
            IReadOnlyList<HttpBackendRoute> routes,
            HttpBackendDispatcher dispatcher,
            HttpWorldPump worldPump,
            CancellationToken cancellationToken)
        {
            _ = cancellationToken;
            _ = worldPump;
            Assert.NotEmpty(routes);
            _dispatcher = dispatcher;
            Stopped = false;
            Ready = false;
            string host = options.Host;
            return ValueTask.FromResult(new HttpBackendBinding(
                host,
                options.Port == 0 ? _boundPort : options.Port,
                (ulong)(_boundPort - 9100)));
        }

        public ValueTask StopAsync(CancellationToken cancellationToken)
        {
            _ = cancellationToken;
            StopCalls++;
            if (_stopFailures > 0)
            {
                _stopFailures--;
                throw new TimeoutException("simulated stop timeout");
            }
            Stopped = true;
            Ready = false;
            return ValueTask.CompletedTask;
        }

        public bool AbandonAfterNativeStop()
        {
            AbandonCalls++;
            _dispatcher = null;
            Stopped = true;
            Ready = false;
            return true;
        }

        public bool QuiesceForPlayExit() => true;

        public ValueTask DisposeAsync() => ValueTask.CompletedTask;

        public void SetReady(bool ready)
        {
            Ready = ready;
        }

        public HttpServerStats GetStats() => HttpServerStats.Empty with
        {
            Generation = (ulong)(_boundPort - 9100),
        };

        public void ReportFatalStartupFailure(string message)
        {
            _ = message;
        }

        internal ValueTask<HttpBackendResponse> SendAsync(
            string method,
            string path,
            ReadOnlyMemory<byte> body = default,
            string queryString = "",
            IReadOnlyDictionary<string, IReadOnlyList<string>>? headers = null,
            HttpBackendExecution execution = HttpBackendExecution.Service,
            ulong remainingTimeoutMilliseconds = ulong.MaxValue)
        {
            HttpBackendDispatcher dispatcher = _dispatcher
                ?? throw new InvalidOperationException("Fake HTTP backend is not started.");
            return dispatcher(
                HttpBackendRequest.Create(
                    method,
                    path,
                    body,
                    queryString,
                    headers,
                    execution: execution,
                    remainingTimeoutMilliseconds: remainingTimeoutMilliseconds),
                CancellationToken.None);
        }
    }

    private sealed class BlockingStopHttpServerBackend : IHttpServerBackend
    {
        private readonly TaskCompletionSource<object?> _stopEntered = new(
            TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly TaskCompletionSource<object?> _allowStop = new(
            TaskCreationOptions.RunContinuationsAsynchronously);

        internal Task StopEntered => _stopEntered.Task;
        internal int StartCalls { get; private set; }
        internal int StopCalls { get; private set; }
        internal int DisposeCalls { get; private set; }
        internal int AbandonCalls { get; private set; }

        public ValueTask<HttpBackendBinding> StartAsync(
            HttpServerOptions options,
            IReadOnlyList<HttpBackendRoute> routes,
            HttpBackendDispatcher dispatcher,
            HttpWorldPump worldPump,
            CancellationToken cancellationToken)
        {
            _ = routes;
            _ = dispatcher;
            _ = worldPump;
            cancellationToken.ThrowIfCancellationRequested();
            StartCalls++;
            return ValueTask.FromResult(new HttpBackendBinding(options.Host, 9101, 1));
        }

        public async ValueTask StopAsync(CancellationToken cancellationToken)
        {
            StopCalls++;
            _stopEntered.TrySetResult(null);
            await _allowStop.Task.WaitAsync(cancellationToken);
        }

        public bool AbandonAfterNativeStop()
        {
            AbandonCalls++;
            return true;
        }

        public bool QuiesceForPlayExit() => true;

        public ValueTask DisposeAsync()
        {
            DisposeCalls++;
            return ValueTask.CompletedTask;
        }

        public void SetReady(bool ready) => _ = ready;

        public HttpServerStats GetStats() => HttpServerStats.Empty with { Generation = 1 };

        public void ReportFatalStartupFailure(string message) => _ = message;

        internal void AllowStop() => _allowStop.TrySetResult(null);
    }

    private sealed class RecordingHttpHandler : HttpMessageHandler
    {
        private readonly HttpResponseMessage _response;

        internal RecordingHttpHandler(HttpResponseMessage response)
        {
            _response = response;
        }

        internal HttpMethod? Method { get; private set; }
        internal string? ContentType { get; private set; }
        internal string? Body { get; private set; }
        internal int SendCalls { get; private set; }

        protected override async Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            SendCalls++;
            Method = request.Method;
            ContentType = request.Content?.Headers.ContentType?.MediaType;
            Body = request.Content is null
                ? null
                : await request.Content.ReadAsStringAsync(cancellationToken);
            return _response;
        }
    }

    private sealed class GatedHttpHandler : HttpMessageHandler
    {
        private readonly HttpResponseMessage _response;
        private readonly TaskCompletionSource<object?> _sendEntered = new(
            TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly TaskCompletionSource<object?> _allowSend = new(
            TaskCreationOptions.RunContinuationsAsynchronously);

        internal GatedHttpHandler(HttpResponseMessage response)
        {
            _response = response;
        }

        internal Task SendEntered => _sendEntered.Task;

        protected override async Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            _ = request;
            _sendEntered.TrySetResult(null);
            await _allowSend.Task.WaitAsync(cancellationToken);
            return _response;
        }

        internal void AllowSend() => _allowSend.TrySetResult(null);
    }

    private sealed class WaitingHttpHandler : HttpMessageHandler
    {
        protected override async Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            _ = request;
            await Task.Delay(Timeout.InfiniteTimeSpan, cancellationToken);
            throw new InvalidOperationException("The cancellation delay unexpectedly completed.");
        }
    }

#if ACACIA_BROWSER
    private sealed class CancellationObservingHttpHandler : HttpMessageHandler
    {
        private readonly TaskCompletionSource<bool> _sendEntered = new(
            TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly TaskCompletionSource<bool> _cancellationObserved = new(
            TaskCreationOptions.RunContinuationsAsynchronously);

        internal Task SendEntered => _sendEntered.Task;
        internal Task CancellationObserved => _cancellationObserved.Task;

        protected override async Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            _ = request;
            _sendEntered.TrySetResult(true);
            try
            {
                await Task.Delay(Timeout.InfiniteTimeSpan, cancellationToken);
                throw new InvalidOperationException("The cancellation delay unexpectedly completed.");
            }
            finally
            {
                if (cancellationToken.IsCancellationRequested)
                    _cancellationObserved.TrySetResult(true);
            }
        }
    }

    private sealed class UncooperativeResponseHttpHandler : HttpMessageHandler
    {
        private readonly HttpResponseMessage _response;
        private readonly TaskCompletionSource<bool> _sendEntered = new(
            TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly TaskCompletionSource<bool> _allowSend = new(
            TaskCreationOptions.RunContinuationsAsynchronously);

        internal UncooperativeResponseHttpHandler(HttpResponseMessage response)
        {
            _response = response;
        }

        internal Task SendEntered => _sendEntered.Task;

        internal void AllowSend() => _allowSend.TrySetResult(true);

        protected override async Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            _ = request;
            _ = cancellationToken;
            _sendEntered.TrySetResult(true);
            await _allowSend.Task.ConfigureAwait(false);
            return _response;
        }
    }

    private sealed class TrackingHttpResponseMessage : HttpResponseMessage
    {
        private readonly TaskCompletionSource<bool> _disposed = new(
            TaskCreationOptions.RunContinuationsAsynchronously);

        internal TrackingHttpResponseMessage(HttpStatusCode statusCode)
            : base(statusCode)
        {
        }

        internal Task Disposed => _disposed.Task;

        protected override void Dispose(bool disposing)
        {
            if (disposing)
                _disposed.TrySetResult(true);
            base.Dispose(disposing);
        }
    }
#endif

    private sealed class UncooperativeHttpHandler : HttpMessageHandler
    {
        private readonly TaskCompletionSource<bool> _sendEntered = new(
            TaskCreationOptions.RunContinuationsAsynchronously);
        private readonly TaskCompletionSource<bool> _allowSend = new(
            TaskCreationOptions.RunContinuationsAsynchronously);

        internal Task SendEntered => _sendEntered.Task;

        internal void AllowSend() => _allowSend.TrySetResult(true);

        protected override async Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            _ = request;
            _ = cancellationToken;
            _sendEntered.TrySetResult(true);
            await _allowSend.Task.ConfigureAwait(false);
            return new HttpResponseMessage(HttpStatusCode.NoContent);
        }
    }

    private sealed class UnrelatedCancellationHttpHandler : HttpMessageHandler
    {
        private readonly CancellationToken _cancellationToken;

        internal UnrelatedCancellationHttpHandler(CancellationToken cancellationToken)
        {
            _cancellationToken = cancellationToken;
        }

        protected override Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            _ = request;
            _ = cancellationToken;
            return Task.FromException<HttpResponseMessage>(
                new OperationCanceledException(_cancellationToken));
        }
    }

    private sealed class TextHttpHandler : HttpMessageHandler
    {
        private readonly string _body;

        internal TextHttpHandler(string body)
        {
            _body = body;
        }

        protected override Task<HttpResponseMessage> SendAsync(
            HttpRequestMessage request,
            CancellationToken cancellationToken)
        {
            _ = request;
            cancellationToken.ThrowIfCancellationRequested();
            return Task.FromResult(new HttpResponseMessage(HttpStatusCode.OK)
            {
                Content = new StringContent(_body, Encoding.UTF8, "text/plain"),
            });
        }
    }

    private sealed class HttpFixtureLoadContext : AssemblyLoadContext
    {
        internal HttpFixtureLoadContext(string name)
            : base(name, isCollectible: true)
        {
        }

        protected override Assembly? Load(AssemblyName assemblyName)
        {
            Assembly engine = typeof(AcaciaHttp).Assembly;
            return AssemblyName.ReferenceMatchesDefinition(engine.GetName(), assemblyName)
                ? engine
                : null;
        }
    }

    private sealed class UnknownLengthHttpContent : HttpContent
    {
        private readonly byte[] _payload;

        internal UnknownLengthHttpContent(byte[] payload)
        {
            _payload = payload;
        }

        protected override Task SerializeToStreamAsync(
            Stream stream,
            TransportContext? context)
        {
            _ = context;
            return stream.WriteAsync(_payload).AsTask();
        }

        protected override Task SerializeToStreamAsync(
            Stream stream,
            TransportContext? context,
            CancellationToken cancellationToken)
        {
            _ = context;
            return stream.WriteAsync(_payload, cancellationToken).AsTask();
        }

        protected override bool TryComputeLength(out long length)
        {
            length = 0;
            return false;
        }
    }

    private sealed class HttpTestService
    {
        internal HttpTestService(string prefix)
        {
            Prefix = prefix;
        }

        internal string Prefix { get; }
    }

    private sealed class SingleServiceProvider : IServiceProvider
    {
        private readonly object _service;

        internal SingleServiceProvider(object service)
        {
            _service = service;
        }

        public object? GetService(Type serviceType) =>
            serviceType.IsInstanceOfType(_service) ? _service : null;
    }

    private static IReadOnlyDictionary<string, IReadOnlyList<string>> Headers(
        string name,
        string value) => new Dictionary<string, IReadOnlyList<string>>(StringComparer.OrdinalIgnoreCase)
        {
            [name] = new[] { value },
        };
}

[CollectionDefinition("Acacia HTTP", DisableParallelization = true)]
public sealed class AcaciaHttpCollection;

internal sealed record HttpClientRequestDto(
    [property: JsonPropertyName("playerId")] string PlayerId);

internal sealed record HttpClientResponseDto(
    [property: JsonPropertyName("message")] string Message);

internal sealed class HttpUnregisteredDto;

internal sealed class HttpGameplayScopedDto
{
    public string? Value { get; set; }
}

[JsonSerializable(typeof(HttpClientRequestDto))]
[JsonSerializable(typeof(HttpClientResponseDto))]
internal partial class HttpFoundationJsonContext : JsonSerializerContext;
