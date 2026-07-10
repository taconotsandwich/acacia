#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Net;
using System.Net.Http.Headers;
using System.Runtime.Loader;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine;

public enum AcaciaHttpError : byte
{
    Timeout,
    RequestTooLarge,
    ResponseTooLarge,
    InvalidJson,
    NonSuccessStatus,
}

public sealed class AcaciaHttpException : Exception
{
    internal AcaciaHttpException(
        AcaciaHttpError error,
        string message,
        HttpStatusCode? statusCode = null,
        Exception? innerException = null)
        : base(message, innerException)
    {
        Error = error;
        StatusCode = statusCode;
    }

    public AcaciaHttpError Error { get; }
    public HttpStatusCode? StatusCode { get; }
}

public sealed record AcaciaHttpOptions
{
    public TimeSpan RequestTimeout { get; init; } = TimeSpan.FromSeconds(30);
    public int MaxRequestBodyBytes { get; init; } = 1024 * 1024;
    public int MaxResponseBodyBytes { get; init; } = 4 * 1024 * 1024;

    internal void Validate()
    {
        if (RequestTimeout <= TimeSpan.Zero || RequestTimeout == Timeout.InfiniteTimeSpan)
            throw new ArgumentOutOfRangeException(nameof(RequestTimeout));
        if (MaxRequestBodyBytes is <= 0 or > 256 * 1024 * 1024)
            throw new ArgumentOutOfRangeException(nameof(MaxRequestBodyBytes));
        if (MaxResponseBodyBytes is <= 0 or > 256 * 1024 * 1024)
            throw new ArgumentOutOfRangeException(nameof(MaxResponseBodyBytes));
    }
}

public static class AcaciaHttp
{
    private static readonly object s_configurationGate = new();
    private static readonly HttpClientState s_initialState = new(
        new HttpClient(),
        new AcaciaHttpOptions(),
        null);
    private static HttpClientState s_hostState = s_initialState;
    private static HttpClientState s_state = s_initialState;

    public static AcaciaHttpOptions DefaultOptions
    {
        get => Volatile.Read(ref s_state).Options;
        set
        {
            ArgumentNullException.ThrowIfNull(value);
            value.Validate();
            ConfigureForCurrentScope(client: null, options: value);
        }
    }

    public static void Configure(HttpClient client)
    {
        ArgumentNullException.ThrowIfNull(client);
        ConfigureForCurrentScope(client, options: null);
    }

    public static void Configure(HttpClient client, AcaciaHttpOptions options)
    {
        ArgumentNullException.ThrowIfNull(client);
        ArgumentNullException.ThrowIfNull(options);
        options.Validate();
        ConfigureForCurrentScope(client, options);
    }

    public static Task<HttpResponseMessage> SendAsync(
        HttpRequestMessage request,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(request);
        return SendBoundedAsync(request, Volatile.Read(ref s_state), cancellationToken);
    }

    public static ValueTask<T?> SendAsync<T>(
        HttpRequestMessage request,
        CancellationToken cancellationToken = default)
    {
        return SendJsonAsync(request, HttpTypeRegistry.Get<T>(), cancellationToken);
    }

    public static ValueTask<T?> SendAsync<T>(
        HttpRequestMessage request,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(responseType);
        return SendJsonAsync(request, responseType, cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(
        string requestUri,
        CancellationToken cancellationToken = default)
    {
        return GetAsync<T>(CreateUri(requestUri), cancellationToken);
    }

    public static Task<HttpResponseMessage> GetAsync(
        string requestUri,
        CancellationToken cancellationToken = default) =>
        GetAsync(CreateUri(requestUri), cancellationToken);

    public static Task<HttpResponseMessage> GetAsync(
        Uri requestUri,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        return SendOwnedRequestAsync(new HttpRequestMessage(HttpMethod.Get, requestUri), cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(
        Uri requestUri,
        CancellationToken cancellationToken = default)
    {
        return SendWithoutBodyAsync(HttpMethod.Get, requestUri, HttpTypeRegistry.Get<T>(), cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(
        string requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default)
    {
        return GetAsync(CreateUri(requestUri), responseType, cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(responseType);
        return SendWithoutBodyAsync(HttpMethod.Get, requestUri, responseType, cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(
        string requestUri,
        CancellationToken cancellationToken = default)
    {
        return DeleteAsync<T>(CreateUri(requestUri), cancellationToken);
    }

    public static Task<HttpResponseMessage> DeleteAsync(
        string requestUri,
        CancellationToken cancellationToken = default) =>
        DeleteAsync(CreateUri(requestUri), cancellationToken);

    public static Task<HttpResponseMessage> DeleteAsync(
        Uri requestUri,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        return SendOwnedRequestAsync(new HttpRequestMessage(HttpMethod.Delete, requestUri), cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(
        Uri requestUri,
        CancellationToken cancellationToken = default)
    {
        return SendWithoutBodyAsync(HttpMethod.Delete, requestUri, HttpTypeRegistry.Get<T>(), cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(responseType);
        return SendWithoutBodyAsync(HttpMethod.Delete, requestUri, responseType, cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(
        string requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken = default)
    {
        return DeleteAsync(CreateUri(requestUri), responseType, cancellationToken);
    }

    public static Task<HttpResponseMessage> PostAsync<TRequest>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return PostAsync(CreateUri(requestUri), body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PostAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return SendBodyAsync(HttpMethod.Post, requestUri, body, HttpTypeRegistry.Get<TRequest>(), cancellationToken);
    }

    public static Task<HttpResponseMessage> PostAsync<TRequest>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default)
    {
        return PostAsync(CreateUri(requestUri), body, requestType, cancellationToken);
    }

    public static Task<HttpResponseMessage> PostAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestType);
        return SendBodyAsync(HttpMethod.Post, requestUri, body, requestType, cancellationToken);
    }

    public static ValueTask<TResponse?> PostAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return PostAsync<TRequest, TResponse>(CreateUri(requestUri), body, cancellationToken);
    }

    public static ValueTask<TResponse?> PostAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return SendBodyForJsonAsync(
            HttpMethod.Post,
            requestUri,
            body,
            HttpTypeRegistry.Get<TRequest>(),
            HttpTypeRegistry.Get<TResponse>(),
            cancellationToken);
    }

    public static ValueTask<TResponse?> PostAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default)
    {
        return PostAsync(
            CreateUri(requestUri),
            body,
            requestType,
            responseType,
            cancellationToken);
    }

    public static ValueTask<TResponse?> PostAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestType);
        ArgumentNullException.ThrowIfNull(responseType);
        return SendBodyForJsonAsync(
            HttpMethod.Post,
            requestUri,
            body,
            requestType,
            responseType,
            cancellationToken);
    }

    public static Task<HttpResponseMessage> PutAsync<TRequest>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return PutAsync(CreateUri(requestUri), body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PutAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return SendBodyAsync(HttpMethod.Put, requestUri, body, HttpTypeRegistry.Get<TRequest>(), cancellationToken);
    }

    public static Task<HttpResponseMessage> PutAsync<TRequest>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default)
    {
        return PutAsync(CreateUri(requestUri), body, requestType, cancellationToken);
    }

    public static Task<HttpResponseMessage> PutAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestType);
        return SendBodyAsync(HttpMethod.Put, requestUri, body, requestType, cancellationToken);
    }

    public static ValueTask<TResponse?> PutAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return PutAsync<TRequest, TResponse>(CreateUri(requestUri), body, cancellationToken);
    }

    public static ValueTask<TResponse?> PutAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return SendBodyForJsonAsync(
            HttpMethod.Put,
            requestUri,
            body,
            HttpTypeRegistry.Get<TRequest>(),
            HttpTypeRegistry.Get<TResponse>(),
            cancellationToken);
    }

    public static ValueTask<TResponse?> PutAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default)
    {
        return PutAsync(
            CreateUri(requestUri),
            body,
            requestType,
            responseType,
            cancellationToken);
    }

    public static ValueTask<TResponse?> PutAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestType);
        ArgumentNullException.ThrowIfNull(responseType);
        return SendBodyForJsonAsync(
            HttpMethod.Put,
            requestUri,
            body,
            requestType,
            responseType,
            cancellationToken);
    }

    public static Task<HttpResponseMessage> PatchAsync<TRequest>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return PatchAsync(CreateUri(requestUri), body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PatchAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return SendBodyAsync(HttpMethod.Patch, requestUri, body, HttpTypeRegistry.Get<TRequest>(), cancellationToken);
    }

    public static Task<HttpResponseMessage> PatchAsync<TRequest>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default)
    {
        return PatchAsync(CreateUri(requestUri), body, requestType, cancellationToken);
    }

    public static Task<HttpResponseMessage> PatchAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestType);
        return SendBodyAsync(HttpMethod.Patch, requestUri, body, requestType, cancellationToken);
    }

    public static ValueTask<TResponse?> PatchAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return PatchAsync<TRequest, TResponse>(CreateUri(requestUri), body, cancellationToken);
    }

    public static ValueTask<TResponse?> PatchAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default)
    {
        return SendBodyForJsonAsync(
            HttpMethod.Patch,
            requestUri,
            body,
            HttpTypeRegistry.Get<TRequest>(),
            HttpTypeRegistry.Get<TResponse>(),
            cancellationToken);
    }

    public static ValueTask<TResponse?> PatchAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default)
    {
        return PatchAsync(
            CreateUri(requestUri),
            body,
            requestType,
            responseType,
            cancellationToken);
    }

    public static ValueTask<TResponse?> PatchAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(requestType);
        ArgumentNullException.ThrowIfNull(responseType);
        return SendBodyForJsonAsync(
            HttpMethod.Patch,
            requestUri,
            body,
            requestType,
            responseType,
            cancellationToken);
    }

    private static async Task<HttpResponseMessage> SendBodyAsync<TRequest>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        HttpClientState state = Volatile.Read(ref s_state);
        var request = CreateJsonRequest(method, requestUri, body, requestType, state.Options);
        try
        {
            return await SendBoundedAsync(
                request,
                state,
                cancellationToken,
                requestBodyIsValidated: true).ConfigureAwait(false);
        }
        finally
        {
            request.Dispose();
        }
    }

    private static async ValueTask<TResponse?> SendBodyForJsonAsync<TRequest, TResponse>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        HttpClientState state = Volatile.Read(ref s_state);
        using HttpRequestMessage request = CreateJsonRequest(
            method,
            requestUri,
            body,
            requestType,
            state.Options);
        return await SendJsonAsync(
            request,
            responseType,
            state,
            cancellationToken,
            requestBodyIsValidated: true).ConfigureAwait(false);
    }

    private static async ValueTask<T?> SendWithoutBodyAsync<T>(
        HttpMethod method,
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        HttpClientState state = Volatile.Read(ref s_state);
        using var request = new HttpRequestMessage(method, requestUri);
        return await SendJsonAsync(request, responseType, state, cancellationToken).ConfigureAwait(false);
    }

    private static async ValueTask<T?> SendJsonAsync<T>(
        HttpRequestMessage request,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken)
    {
        return await SendJsonAsync(
            request,
            responseType,
            Volatile.Read(ref s_state),
            cancellationToken,
            requestBodyIsValidated: false).ConfigureAwait(false);
    }

    private static async ValueTask<T?> SendJsonAsync<T>(
        HttpRequestMessage request,
        JsonTypeInfo<T> responseType,
        HttpClientState state,
        CancellationToken cancellationToken,
        bool requestBodyIsValidated = false)
    {
        ArgumentNullException.ThrowIfNull(request);
        using HttpResponseMessage response = await SendBoundedAsync(
            request,
            state,
            cancellationToken,
            requestBodyIsValidated).ConfigureAwait(false);
        if (!response.IsSuccessStatusCode)
        {
            throw new AcaciaHttpException(
                AcaciaHttpError.NonSuccessStatus,
                $"HTTP request failed with status {(int)response.StatusCode}.",
                response.StatusCode);
        }

        byte[] payload = await response.Content.ReadAsByteArrayAsync().ConfigureAwait(false);
        if (payload.Length == 0)
            return default;
        try
        {
            return HttpTypeRegistry.Deserialize(payload, responseType);
        }
        catch (JsonException exception)
        {
            throw new AcaciaHttpException(
                AcaciaHttpError.InvalidJson,
                "HTTP response did not contain valid JSON for the requested type.",
                response.StatusCode,
                exception);
        }
    }

    private static HttpRequestMessage CreateJsonRequest<T>(
        HttpMethod method,
        Uri requestUri,
        T body,
        JsonTypeInfo<T> requestType,
        AcaciaHttpOptions options)
    {
        byte[] payload = HttpTypeRegistry.Serialize(body, requestType);
        int maximumBodyBytes = options.MaxRequestBodyBytes;
        if (payload.Length > maximumBodyBytes)
        {
            throw new AcaciaHttpException(
                AcaciaHttpError.RequestTooLarge,
                $"HTTP request body exceeds the configured {maximumBodyBytes}-byte limit.");
        }
        var content = new ByteArrayContent(payload);
        content.Headers.ContentType = new MediaTypeHeaderValue("application/json")
        {
            CharSet = "utf-8",
        };
        return new HttpRequestMessage(method, requestUri) { Content = content };
    }

    private static Uri CreateUri(string requestUri)
    {
        if (string.IsNullOrWhiteSpace(requestUri))
            throw new ArgumentException("HTTP request URI must not be empty.", nameof(requestUri));
        return new Uri(requestUri, UriKind.RelativeOrAbsolute);
    }

    internal static HttpClient SwapClient(HttpClient client)
    {
        ArgumentNullException.ThrowIfNull(client);
        lock (s_configurationGate)
        {
            HttpClientState current = Volatile.Read(ref s_state);
            var replacement = new HttpClientState(client, s_hostState.Options, null);
            s_hostState = replacement;
            Volatile.Write(ref s_state, replacement);
            return current.Client;
        }
    }

    internal static void ReleaseGameplayAssembly(AssemblyLoadContext context)
    {
        ArgumentNullException.ThrowIfNull(context);
        lock (s_configurationGate)
        {
            HttpClientState current = Volatile.Read(ref s_state);
            if (current.GameplayOwner is not null
                && current.GameplayOwner.TryGetTarget(out AssemblyLoadContext? owner)
                && ReferenceEquals(owner, context))
            {
                Volatile.Write(ref s_state, s_hostState);
            }
        }
    }

    private static async Task<HttpResponseMessage> SendOwnedRequestAsync(
        HttpRequestMessage request,
        CancellationToken cancellationToken)
    {
        try
        {
            return await SendAsync(request, cancellationToken).ConfigureAwait(false);
        }
        finally
        {
            request.Dispose();
        }
    }

    private static async Task<HttpResponseMessage> SendBoundedAsync(
        HttpRequestMessage request,
        HttpClientState state,
        CancellationToken cancellationToken,
        bool requestBodyIsValidated = false)
    {
        HttpContent? originalRequestContent = request.Content;
        ByteArrayContent? bufferedRequestContent = null;
        HttpResponseMessage? response = null;
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken);
        timeout.CancelAfter(state.Options.RequestTimeout);
        try
        {
            if (originalRequestContent is not null && !requestBodyIsValidated)
            {
                byte[] requestBody = await ReadBoundedAsync(
                    originalRequestContent,
                    state.Options.MaxRequestBodyBytes,
                    AcaciaHttpError.RequestTooLarge,
                    "request",
                    timeout.Token).ConfigureAwait(false);
                bufferedRequestContent = CreateBufferedContent(
                    requestBody,
                    originalRequestContent.Headers);
                request.Content = bufferedRequestContent;
            }

            response = await state.Client.SendAsync(
                request,
                HttpCompletionOption.ResponseHeadersRead,
                timeout.Token).ConfigureAwait(false);
            HttpContent originalResponseContent = response.Content;
            byte[] responseBody = await ReadBoundedAsync(
                originalResponseContent,
                state.Options.MaxResponseBodyBytes,
                AcaciaHttpError.ResponseTooLarge,
                "response",
                timeout.Token).ConfigureAwait(false);
            ByteArrayContent bufferedResponseContent = CreateBufferedContent(
                responseBody,
                originalResponseContent.Headers);
            response.Content = bufferedResponseContent;
            originalResponseContent.Dispose();

            HttpResponseMessage completed = response;
            response = null;
            return completed;
        }
        catch (OperationCanceledException exception) when (!cancellationToken.IsCancellationRequested)
        {
            throw new AcaciaHttpException(
                AcaciaHttpError.Timeout,
                "HTTP request exceeded its configured timeout.",
                innerException: exception);
        }
        finally
        {
            response?.Dispose();
            if (bufferedRequestContent is not null)
            {
                request.Content = originalRequestContent;
                bufferedRequestContent.Dispose();
            }
        }
    }

    private static async ValueTask<byte[]> ReadBoundedAsync(
        HttpContent content,
        int maximumBytes,
        AcaciaHttpError error,
        string direction,
        CancellationToken cancellationToken)
    {
        long? contentLength = content.Headers.ContentLength;
        if (contentLength > maximumBytes)
        {
            throw new AcaciaHttpException(
                error,
                $"HTTP {direction} body exceeds the configured {maximumBytes}-byte limit.");
        }

        int initialCapacity = contentLength is > 0 and <= int.MaxValue
            ? (int)contentLength.Value
            : Math.Min(16 * 1024, maximumBytes);
        using var payload = new BoundedHttpBuffer(
            maximumBytes,
            initialCapacity,
            error,
            direction);
        await content.CopyToAsync(payload, cancellationToken).ConfigureAwait(false);
        return payload.ToArray();
    }

    private static ByteArrayContent CreateBufferedContent(
        byte[] payload,
        HttpContentHeaders sourceHeaders)
    {
        var content = new ByteArrayContent(payload);
        foreach ((string name, IEnumerable<string> values) in sourceHeaders)
        {
            if (string.Equals(name, "Content-Length", StringComparison.OrdinalIgnoreCase))
                continue;
            if (!content.Headers.TryAddWithoutValidation(name, values))
            {
                content.Dispose();
                throw new InvalidOperationException($"Unable to preserve HTTP content header '{name}'.");
            }
        }
        return content;
    }

    private static void ConfigureForCurrentScope(
        HttpClient? client,
        AcaciaHttpOptions? options)
    {
        HttpTypeRegistry.WithActiveGameplayOwner(gameplayOwner =>
        {
            lock (s_configurationGate)
            {
                HttpClientState baseline = gameplayOwner is not null
                    ? Volatile.Read(ref s_state)
                    : s_hostState;
                var replacement = new HttpClientState(
                    client ?? baseline.Client,
                    options ?? baseline.Options,
                    gameplayOwner is not null
                        ? new WeakReference<AssemblyLoadContext>(gameplayOwner)
                        : null);
                if (gameplayOwner is null)
                    s_hostState = replacement;
                Volatile.Write(ref s_state, replacement);
            }
        });
    }

    private sealed class BoundedHttpBuffer : Stream
    {
        private readonly int _maximumBytes;
        private readonly AcaciaHttpError _error;
        private readonly string _direction;
        private readonly MemoryStream _buffer;

        internal BoundedHttpBuffer(
            int maximumBytes,
            int initialCapacity,
            AcaciaHttpError error,
            string direction)
        {
            _maximumBytes = maximumBytes;
            _error = error;
            _direction = direction;
            _buffer = new MemoryStream(initialCapacity);
        }

        public override bool CanRead => false;
        public override bool CanSeek => false;
        public override bool CanWrite => true;
        public override long Length => _buffer.Length;

        public override long Position
        {
            get => _buffer.Position;
            set => throw new NotSupportedException();
        }

        public override void Flush()
        {
        }

        public override Task FlushAsync(CancellationToken cancellationToken)
        {
            cancellationToken.ThrowIfCancellationRequested();
            return Task.CompletedTask;
        }

        public override int Read(byte[] buffer, int offset, int count)
        {
            _ = buffer;
            _ = offset;
            _ = count;
            throw new NotSupportedException();
        }

        public override long Seek(long offset, SeekOrigin origin)
        {
            _ = offset;
            _ = origin;
            throw new NotSupportedException();
        }

        public override void SetLength(long value)
        {
            _ = value;
            throw new NotSupportedException();
        }

        public override void Write(byte[] buffer, int offset, int count)
        {
            EnsureWithinLimit(count);
            _buffer.Write(buffer, offset, count);
        }

        public override void Write(ReadOnlySpan<byte> buffer)
        {
            EnsureWithinLimit(buffer.Length);
            _buffer.Write(buffer);
        }

        public override ValueTask WriteAsync(
            ReadOnlyMemory<byte> buffer,
            CancellationToken cancellationToken = default)
        {
            cancellationToken.ThrowIfCancellationRequested();
            EnsureWithinLimit(buffer.Length);
            _buffer.Write(buffer.Span);
            return ValueTask.CompletedTask;
        }

        public override Task WriteAsync(
            byte[] buffer,
            int offset,
            int count,
            CancellationToken cancellationToken)
        {
            cancellationToken.ThrowIfCancellationRequested();
            Write(buffer, offset, count);
            return Task.CompletedTask;
        }

        public override void WriteByte(byte value)
        {
            EnsureWithinLimit(1);
            _buffer.WriteByte(value);
        }

        internal byte[] ToArray() => _buffer.ToArray();

        protected override void Dispose(bool disposing)
        {
            if (disposing)
                _buffer.Dispose();
            base.Dispose(disposing);
        }

        private void EnsureWithinLimit(int count)
        {
            if (_buffer.Length + count > _maximumBytes)
            {
                throw new AcaciaHttpException(
                    _error,
                    $"HTTP {_direction} body exceeds the configured {_maximumBytes}-byte limit.");
            }
        }
    }

    private sealed record HttpClientState(
        HttpClient Client,
        AcaciaHttpOptions Options,
        WeakReference<AssemblyLoadContext>? GameplayOwner);
}
#endif
