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
    private static readonly object s_playOperationGate = new();
    private static CancellationTokenSource? s_playLifetime;
    private static int s_activeOperations;
    private static int s_activePublications;
    private static long s_operationEpoch = 0;
    private static bool s_playGenerationActive;
    private static bool s_playClosing;
    private static TimeSpan s_playExitDrainTimeout = TimeSpan.FromSeconds(5);
    private static Action? s_beforeCompletionPublicationForTests;

    internal static bool CanBeginPlayGeneration
    {
        get
        {
            lock (s_playOperationGate)
                return !s_playGenerationActive
                    && s_activeOperations == 0
                    && s_activePublications == 0;
        }
    }

    internal static void BeginPlayGeneration()
    {
        lock (s_playOperationGate)
        {
            if (s_playGenerationActive
                || s_activeOperations != 0
                || s_activePublications != 0)
            {
                throw new InvalidOperationException(
                    "Outbound HTTP operations must be idle before managed play begins.");
            }
            s_playLifetime?.Dispose();
            s_playLifetime = new CancellationTokenSource();
            s_playGenerationActive = true;
            s_playClosing = false;
        }
    }

    internal static bool QuiesceForPlayExit()
    {
        CancellationTokenSource? lifetime;
#if !ACACIA_BROWSER
        TimeSpan drainTimeout;
#endif
        lock (s_playOperationGate)
        {
            s_playClosing = true;
            lifetime = s_playLifetime;
#if ACACIA_BROWSER
            s_operationEpoch = unchecked(s_operationEpoch + 1);
            s_activeOperations = 0;
            s_activePublications = 0;
            Monitor.PulseAll(s_playOperationGate);
#else
            drainTimeout = s_playExitDrainTimeout;
#endif
        }

        bool succeeded = true;
        try
        {
            lifetime?.Cancel();
        }
        catch
        {
            succeeded = false;
        }

#if !ACACIA_BROWSER
        long deadline = Environment.TickCount64 + (long)drainTimeout.TotalMilliseconds;
        lock (s_playOperationGate)
        {
            while (s_activeOperations != 0)
            {
                long remaining = deadline - Environment.TickCount64;
                if (remaining <= 0)
                    return false;
                Monitor.Wait(s_playOperationGate, TimeSpan.FromMilliseconds(remaining));
            }
        }
#endif
        return succeeded;
    }

    internal static bool ResetForPlayExit()
    {
        CancellationTokenSource? lifetime;
        lock (s_playOperationGate)
        {
            if (s_activeOperations != 0 || s_activePublications != 0)
                return false;
            lifetime = s_playLifetime;
            s_playLifetime = null;
            s_playGenerationActive = false;
            s_playClosing = false;
        }
        lifetime?.Dispose();
        return true;
    }

    internal static Action? BeforeCompletionPublicationForTests
    {
        get => Volatile.Read(ref s_beforeCompletionPublicationForTests);
        set => Volatile.Write(ref s_beforeCompletionPublicationForTests, value);
    }

    internal static int ActiveOperationCountForTests
    {
        get
        {
            lock (s_playOperationGate)
                return s_activeOperations;
        }
    }

    internal static TimeSpan PlayExitDrainTimeoutForTests
    {
        get
        {
            lock (s_playOperationGate)
                return s_playExitDrainTimeout;
        }
        set
        {
            if (value <= TimeSpan.Zero)
                throw new ArgumentOutOfRangeException(nameof(value));
            lock (s_playOperationGate)
                s_playExitDrainTimeout = value;
        }
    }

    public static AcaciaHttpOptions DefaultOptions
    {
        get
        {
            using IDisposable admission = ManagedServiceStartGate.Enter();
            return Volatile.Read(ref s_state).Options;
        }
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
        return TrackOutboundOperation(operation => SendBoundedWorkerAsync(
            request,
            Volatile.Read(ref s_state),
            cancellationToken,
            operation.GenerationToken));
    }

    public static ValueTask<T?> SendAsync<T>(
        HttpRequestMessage request,
        CancellationToken cancellationToken = default)
    {
        return SendJsonAsync<T>(request, cancellationToken);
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
        return SendOwnedRequestAsync(HttpMethod.Get, requestUri, cancellationToken);
    }

    public static ValueTask<T?> GetAsync<T>(
        Uri requestUri,
        CancellationToken cancellationToken = default)
    {
        return SendWithoutBodyAsync<T>(HttpMethod.Get, requestUri, cancellationToken);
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
        return SendOwnedRequestAsync(HttpMethod.Delete, requestUri, cancellationToken);
    }

    public static ValueTask<T?> DeleteAsync<T>(
        Uri requestUri,
        CancellationToken cancellationToken = default)
    {
        return SendWithoutBodyAsync<T>(HttpMethod.Delete, requestUri, cancellationToken);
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
        return SendBodyAsync(HttpMethod.Post, requestUri, body, cancellationToken);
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
        return SendBodyForJsonAsync<TRequest, TResponse>(
            HttpMethod.Post,
            requestUri,
            body,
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
        return SendBodyForJsonAsync<TRequest, TResponse>(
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
        return SendBodyAsync(HttpMethod.Put, requestUri, body, cancellationToken);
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
        return SendBodyForJsonAsync<TRequest, TResponse>(
            HttpMethod.Put,
            requestUri,
            body,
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
        return SendBodyForJsonAsync<TRequest, TResponse>(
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
        return SendBodyAsync(HttpMethod.Patch, requestUri, body, cancellationToken);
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
        return SendBodyForJsonAsync<TRequest, TResponse>(
            HttpMethod.Patch,
            requestUri,
            body,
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
        return SendBodyForJsonAsync<TRequest, TResponse>(
            HttpMethod.Patch,
            requestUri,
            body,
            requestType,
            responseType,
            cancellationToken);
    }

    private static Task<HttpResponseMessage> SendBodyAsync<TRequest>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken) =>
        TrackOutboundOperation(operation => SendBodyWorkerAsync(
            method,
            requestUri,
            body,
            HttpTypeRegistry.Get<TRequest>(),
            cancellationToken,
            operation.GenerationToken));

    private static Task<HttpResponseMessage> SendBodyAsync<TRequest>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken) =>
        TrackOutboundOperation(operation => SendBodyWorkerAsync(
            method,
            requestUri,
            body,
            requestType,
            cancellationToken,
            operation.GenerationToken));

    private static async Task<HttpResponseMessage> SendBodyWorkerAsync<TRequest>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken,
        CancellationToken generationToken)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        HttpClientState state = Volatile.Read(ref s_state);
        var request = CreateJsonRequest(method, requestUri, body, requestType, state.Options);
        try
        {
            return await SendBoundedWorkerAsync(
                request,
                state,
                cancellationToken,
                generationToken,
                requestBodyIsValidated: true).ConfigureAwait(false);
        }
        finally
        {
            request.Dispose();
        }
    }

    private static ValueTask<TResponse?> SendBodyForJsonAsync<TRequest, TResponse>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken) =>
        new(TrackOutboundOperation(operation => SendBodyForJsonWorkerAsync(
            method,
            requestUri,
            body,
            HttpTypeRegistry.Get<TRequest>(),
            HttpTypeRegistry.Get<TResponse>(),
            cancellationToken,
            operation.GenerationToken)));

    private static ValueTask<TResponse?> SendBodyForJsonAsync<TRequest, TResponse>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken) =>
        new(TrackOutboundOperation(operation => SendBodyForJsonWorkerAsync(
            method,
            requestUri,
            body,
            requestType,
            responseType,
            cancellationToken,
            operation.GenerationToken)));

    private static async Task<TResponse?> SendBodyForJsonWorkerAsync<TRequest, TResponse>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken,
        CancellationToken generationToken)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        HttpClientState state = Volatile.Read(ref s_state);
        using HttpRequestMessage request = CreateJsonRequest(
            method,
            requestUri,
            body,
            requestType,
            state.Options);
        return await SendJsonWorkerAsync(
            request,
            responseType,
            state,
            cancellationToken,
            generationToken,
            requestBodyIsValidated: true).ConfigureAwait(false);
    }

    private static ValueTask<T?> SendWithoutBodyAsync<T>(
        HttpMethod method,
        Uri requestUri,
        CancellationToken cancellationToken) =>
        new(TrackOutboundOperation(operation => SendWithoutBodyWorkerAsync(
            method,
            requestUri,
            HttpTypeRegistry.Get<T>(),
            cancellationToken,
            operation.GenerationToken)));

    private static ValueTask<T?> SendWithoutBodyAsync<T>(
        HttpMethod method,
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken) =>
        new(TrackOutboundOperation(operation => SendWithoutBodyWorkerAsync(
            method,
            requestUri,
            responseType,
            cancellationToken,
            operation.GenerationToken)));

    private static async Task<T?> SendWithoutBodyWorkerAsync<T>(
        HttpMethod method,
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken,
        CancellationToken generationToken)
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        HttpClientState state = Volatile.Read(ref s_state);
        using var request = new HttpRequestMessage(method, requestUri);
        return await SendJsonWorkerAsync(
            request,
            responseType,
            state,
            cancellationToken,
            generationToken,
            requestBodyIsValidated: false).ConfigureAwait(false);
    }

    private static ValueTask<T?> SendJsonAsync<T>(
        HttpRequestMessage request,
        CancellationToken cancellationToken) =>
        new(TrackOutboundOperation(operation => SendJsonWorkerAsync(
            request,
            HttpTypeRegistry.Get<T>(),
            Volatile.Read(ref s_state),
            cancellationToken,
            operation.GenerationToken,
            requestBodyIsValidated: false)));

    private static ValueTask<T?> SendJsonAsync<T>(
        HttpRequestMessage request,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken) =>
        new(TrackOutboundOperation(operation => SendJsonWorkerAsync(
            request,
            responseType,
            Volatile.Read(ref s_state),
            cancellationToken,
            operation.GenerationToken,
            requestBodyIsValidated: false)));

    private static async Task<T?> SendJsonWorkerAsync<T>(
        HttpRequestMessage request,
        JsonTypeInfo<T> responseType,
        HttpClientState state,
        CancellationToken cancellationToken,
        CancellationToken generationToken,
        bool requestBodyIsValidated)
    {
        ArgumentNullException.ThrowIfNull(request);
        using HttpResponseMessage response = await SendBoundedWorkerAsync(
            request,
            state,
            cancellationToken,
            generationToken,
            requestBodyIsValidated).ConfigureAwait(false);
        ThrowIfOperationCanceled(cancellationToken, generationToken);
        if (!response.IsSuccessStatusCode)
        {
            throw new AcaciaHttpException(
                AcaciaHttpError.NonSuccessStatus,
                $"HTTP request failed with status {(int)response.StatusCode}.",
                response.StatusCode);
        }

        byte[] payload = await response.Content.ReadAsByteArrayAsync().ConfigureAwait(false);
        ThrowIfOperationCanceled(cancellationToken, generationToken);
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

    private static Task<HttpResponseMessage> SendOwnedRequestAsync(
        HttpMethod method,
        Uri requestUri,
        CancellationToken cancellationToken) =>
        TrackOutboundOperation(operation => SendOwnedRequestWorkerAsync(
            method,
            requestUri,
            cancellationToken,
            operation.GenerationToken));

    private static async Task<HttpResponseMessage> SendOwnedRequestWorkerAsync(
        HttpMethod method,
        Uri requestUri,
        CancellationToken cancellationToken,
        CancellationToken generationToken)
    {
        using var request = new HttpRequestMessage(method, requestUri);
        return await SendBoundedWorkerAsync(
            request,
            Volatile.Read(ref s_state),
            cancellationToken,
            generationToken).ConfigureAwait(false);
    }

    private static async Task<HttpResponseMessage> SendBoundedWorkerAsync(
        HttpRequestMessage request,
        HttpClientState state,
        CancellationToken cancellationToken,
        CancellationToken generationToken,
        bool requestBodyIsValidated = false)
    {
        HttpContent? originalRequestContent = request.Content;
        ByteArrayContent? bufferedRequestContent = null;
        HttpResponseMessage? response = null;
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(
            cancellationToken,
            generationToken);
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
        catch (OperationCanceledException exception) when (cancellationToken.IsCancellationRequested)
        {
            throw new OperationCanceledException(
                exception.Message,
                exception,
                cancellationToken);
        }
        catch (OperationCanceledException exception) when (generationToken.IsCancellationRequested)
        {
            throw new OperationCanceledException(
                exception.Message,
                exception,
                generationToken);
        }
        catch (OperationCanceledException exception) when (
            timeout.IsCancellationRequested
            && !cancellationToken.IsCancellationRequested
            && !generationToken.IsCancellationRequested)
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

    private static void ThrowIfOperationCanceled(
        CancellationToken cancellationToken,
        CancellationToken generationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        generationToken.ThrowIfCancellationRequested();
    }

    private static Task<T> TrackOutboundOperation<T>(
        Func<OutboundOperation, Task<T>> workerFactory)
    {
        ArgumentNullException.ThrowIfNull(workerFactory);
        OutboundOperation operation = BeginOutboundOperation();
        try
        {
            var completion = new TaskCompletionSource<T>(
                TaskCreationOptions.RunContinuationsAsynchronously);
            Task<T> worker = workerFactory(operation)
                ?? throw new InvalidOperationException("Outbound HTTP worker creation returned null.");
            var publicationState = new OutboundPublication<T>(completion, operation);
            Task publication = worker.ContinueWith(
                static (completed, state) =>
                {
                    var publication = (OutboundPublication<T>)state!;
                    using OutboundPublicationLease? lease =
                        publication.Operation.TryBeginPublication();
                    if (lease is null)
                    {
                        RetireStaleOutboundCompletion(completed);
                        return;
                    }
                    PublishOutboundCompletion(completed, publication.Completion, lease);
                },
                publicationState,
                CancellationToken.None,
                TaskContinuationOptions.ExecuteSynchronously,
                TaskScheduler.Default);
            _ = publication.ContinueWith(
                ReleaseTrackedOperation,
                operation,
                CancellationToken.None,
                TaskContinuationOptions.ExecuteSynchronously,
                TaskScheduler.Default);
            return completion.Task;
        }
        catch
        {
            operation.Dispose();
            throw;
        }
    }

    private static void PublishOutboundCompletion<T>(
        Task<T> completed,
        TaskCompletionSource<T> publicCompletion,
        OutboundPublicationLease lease)
    {
        Exception? publicationFailure = null;
        try
        {
            Volatile.Read(ref s_beforeCompletionPublicationForTests)?.Invoke();
        }
        catch (Exception exception)
        {
            publicationFailure = exception;
        }

        bool published;
        lock (s_playOperationGate)
        {
            if (!lease.IsCurrentEpoch)
            {
                published = false;
            }
            else
            {
                published = true;
                try
                {
                    if (publicationFailure is not null)
                    {
                        publicCompletion.TrySetException(publicationFailure);
                    }
                    else if (completed.IsCanceled)
                    {
                        try
                        {
                            _ = completed.GetAwaiter().GetResult();
                            throw new InvalidOperationException(
                                "A canceled HTTP worker completed without cancellation.");
                        }
                        catch (OperationCanceledException exception)
                        {
                            publicCompletion.TrySetCanceled(exception.CancellationToken);
                        }
                    }
                    else if (completed.IsFaulted)
                    {
                        publicCompletion.TrySetException(completed.Exception!.InnerExceptions);
                    }
                    else
                    {
                        publicCompletion.TrySetResult(completed.Result);
                    }
                }
                catch (Exception exception)
                {
                    publicCompletion.TrySetException(exception);
                }
            }
        }

        if (!published)
            RetireStaleOutboundCompletion(completed);
    }

    private static void RetireStaleOutboundCompletion<T>(Task<T> completed)
    {
        try
        {
            if (completed.IsFaulted)
                _ = completed.Exception;
            else if (completed.Status == TaskStatus.RanToCompletion
                && completed.Result is IDisposable disposable)
            {
                disposable.Dispose();
            }
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine(
                    $"[Acacia.Http] Failed to retire a stale outbound result: {exception}");
            }
            catch
            {
            }
        }
    }

    private static void ReleaseTrackedOperation(Task completed, object? state)
    {
        _ = completed;
        ((OutboundOperation)state!).Dispose();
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
        using IDisposable admission = ManagedServiceStartGate.Enter();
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

    private static OutboundOperation BeginOutboundOperation()
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        lock (s_playOperationGate)
        {
            if (s_playClosing)
            {
                throw new InvalidOperationException(
                    "Outbound HTTP operations are unavailable during managed play shutdown.");
            }
            checked
            {
                s_activeOperations++;
            }
            CancellationToken generationToken = s_playGenerationActive
                ? s_playLifetime?.Token ?? CancellationToken.None
                : CancellationToken.None;
            return new OutboundOperation(generationToken, s_operationEpoch);
        }
    }

    private static void CompleteOutboundOperation(long operationEpoch)
    {
        lock (s_playOperationGate)
        {
            if (operationEpoch != s_operationEpoch)
                return;
            s_activeOperations--;
            if (s_activeOperations == 0)
                Monitor.PulseAll(s_playOperationGate);
        }
    }

    private sealed class OutboundOperation : IDisposable
    {
        private readonly long _operationEpoch;
        private int _completed;

        internal OutboundOperation(CancellationToken generationToken, long operationEpoch)
        {
            GenerationToken = generationToken;
            _operationEpoch = operationEpoch;
        }

        internal CancellationToken GenerationToken { get; }

        internal OutboundPublicationLease? TryBeginPublication()
        {
            lock (s_playOperationGate)
            {
                if (_operationEpoch != s_operationEpoch)
                    return null;
                checked
                {
                    s_activePublications++;
                }
                return new OutboundPublicationLease(_operationEpoch);
            }
        }

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _completed, 1) == 0)
                CompleteOutboundOperation(_operationEpoch);
        }
    }

    private sealed record OutboundPublication<T>(
        TaskCompletionSource<T> Completion,
        OutboundOperation Operation);

    private sealed class OutboundPublicationLease : IDisposable
    {
        private readonly long _operationEpoch;
        private int _released;

        internal OutboundPublicationLease(long operationEpoch)
        {
            _operationEpoch = operationEpoch;
        }

        internal bool IsCurrentEpoch => _operationEpoch == s_operationEpoch;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _released, 1) != 0)
                return;
            lock (s_playOperationGate)
            {
                if (_operationEpoch != s_operationEpoch)
                    return;
                s_activePublications--;
                if (s_activePublications == 0)
                    Monitor.PulseAll(s_playOperationGate);
            }
        }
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
