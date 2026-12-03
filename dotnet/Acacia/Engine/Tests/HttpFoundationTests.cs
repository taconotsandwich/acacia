using System.Net;
using System.Text;
using System.Text.Json.Serialization;
using System.Text.Json.Serialization.Metadata;
using Acacia.Engine.Http;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection("Acacia HTTP")]
public sealed partial class HttpFoundationTests
{
    private const string CollectibleFixtureSource = """
        using Acacia.Engine;
        using Acacia.Engine.Http;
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
                new HttpClientRequestDto("player-7"),
                TestContext.Current.CancellationToken);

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
                "https://service.example/v1/status",
                TestContext.Current.CancellationToken);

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
            handlerThreadId = System.Environment.CurrentManagedThreadId;
            handlerWasThreadPoolThread = Thread.CurrentThread.IsThreadPoolThread;
            return ValueTask.FromResult(HttpResults.Ok());
        });

        await server.StartAsync(cancellationToken: TestContext.Current.CancellationToken);
        FakeHttpServerBackend backend = Assert.Single(backends);
        var completed = new TaskCompletionSource<(int DispatchThreadId, HttpBackendResponse Response)>(
            TaskCreationOptions.RunContinuationsAsynchronously);
        var dispatchThread = new Thread(() =>
        {
            try
            {
                int dispatchThreadId = System.Environment.CurrentManagedThreadId;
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
        (int callerThreadId, HttpBackendResponse result) = await completed.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        dispatchThread.Join();

        Assert.Equal(200, result.StatusCode);
        Assert.True(handlerWasThreadPoolThread);
        Assert.NotEqual(callerThreadId, handlerThreadId);
        await server.StopAsync(TestContext.Current.CancellationToken);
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
        }, TestContext.Current.CancellationToken);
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
        await server.StopAsync(TestContext.Current.CancellationToken);
    }

    [Fact]
    public async Task Routes_StrictlyDecodePercentEncodedUnicode()
    {
        var backends = new List<FakeHttpServerBackend>();
        await using var server = CreateServer(backends);
        server.MapGet("/café/{name}", context => HttpResults.Text(context.RouteValue("name")));

        await server.StartAsync(cancellationToken: TestContext.Current.CancellationToken);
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
        await server.StopAsync(TestContext.Current.CancellationToken);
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
                    new HttpClientRequestDto("player-7"),
                    TestContext.Current.CancellationToken));
            Assert.Equal(AcaciaHttpError.RequestTooLarge, requestError.Error);

            AcaciaHttp.DefaultOptions = AcaciaHttp.DefaultOptions with { MaxRequestBodyBytes = 1024 };
            AcaciaHttpException responseError = await Assert.ThrowsAsync<AcaciaHttpException>(async () =>
                await AcaciaHttp.GetAsync<HttpClientResponseDto>(
                    new Uri("https://service.example/response"),
                    TestContext.Current.CancellationToken));
            Assert.Equal(AcaciaHttpError.ResponseTooLarge, responseError.Error);

            using var timeoutClient = new HttpClient(new WaitingHttpHandler());
            AcaciaHttp.Configure(
                timeoutClient,
                AcaciaHttp.DefaultOptions with { RequestTimeout = TimeSpan.FromMilliseconds(20) });
            AcaciaHttpException timeoutError = await Assert.ThrowsAsync<AcaciaHttpException>(async () =>
                await AcaciaHttp.GetAsync<HttpClientResponseDto>(
                    new Uri("https://service.example/timeout"),
                    TestContext.Current.CancellationToken));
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
                () => AcaciaHttp.SendAsync(oversizedRequest, TestContext.Current.CancellationToken));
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
                () => AcaciaHttp.SendAsync(responseRequest, TestContext.Current.CancellationToken));
            Assert.Equal(AcaciaHttpError.ResponseTooLarge, responseError.Error);

            using var timeoutClient = new HttpClient(new WaitingHttpHandler());
            AcaciaHttp.Configure(
                timeoutClient,
                AcaciaHttp.DefaultOptions with { RequestTimeout = TimeSpan.FromMilliseconds(20) });
            using var timeoutRequest = new HttpRequestMessage(
                HttpMethod.Get,
                "https://service.example/timeout");
            AcaciaHttpException timeoutError = await Assert.ThrowsAsync<AcaciaHttpException>(
                () => AcaciaHttp.SendAsync(timeoutRequest, TestContext.Current.CancellationToken));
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
            Task<HttpResponseMessage> pending = AcaciaHttp.SendAsync(request, TestContext.Current.CancellationToken);
            await gatedHandler.SendEntered.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);

            AcaciaHttp.Configure(replacementClient, new AcaciaHttpOptions
            {
                MaxRequestBodyBytes = 1,
                MaxResponseBodyBytes = 1,
                RequestTimeout = TimeSpan.FromMilliseconds(20),
            });
            gatedHandler.AllowSend();

            using HttpResponseMessage response = await pending.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
            Assert.Equal(4, (await response.Content.ReadAsByteArrayAsync(TestContext.Current.CancellationToken)).Length);
        }
        finally
        {
            gatedHandler.AllowSend();
            AcaciaHttp.Configure(previousClient, previousOptions);
        }
    }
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
