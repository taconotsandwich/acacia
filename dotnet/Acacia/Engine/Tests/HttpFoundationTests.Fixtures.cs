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
