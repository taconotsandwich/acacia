#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Net;
using System.Net.Http.Headers;
using System.Runtime.Loader;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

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

public static partial class AcaciaHttp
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
}
#endif
