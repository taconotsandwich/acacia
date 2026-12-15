#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

public static partial class AcaciaHttp
{
    public static ValueTask<TResponse?> PostAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return SendBodyForJsonAsync<TRequest, TResponse>(HttpMethod.Post, requestUri, body, cancellationToken);
    }

    public static ValueTask<TResponse?> PostAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default
    )
    {
        return PostAsync(CreateUri(requestUri), body, requestType, responseType, cancellationToken);
    }

    public static ValueTask<TResponse?> PostAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(requestType);
        ArgumentNullException.ThrowIfNull(responseType);
        return SendBodyForJsonAsync<TRequest, TResponse>(
            HttpMethod.Post,
            requestUri,
            body,
            requestType,
            responseType,
            cancellationToken
        );
    }

    public static Task<HttpResponseMessage> PutAsync<TRequest>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return PutAsync(CreateUri(requestUri), body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PutAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return SendBodyAsync(HttpMethod.Put, requestUri, body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PutAsync<TRequest>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default
    )
    {
        return PutAsync(CreateUri(requestUri), body, requestType, cancellationToken);
    }

    public static Task<HttpResponseMessage> PutAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(requestType);
        return SendBodyAsync(HttpMethod.Put, requestUri, body, requestType, cancellationToken);
    }

    public static ValueTask<TResponse?> PutAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return PutAsync<TRequest, TResponse>(CreateUri(requestUri), body, cancellationToken);
    }

    public static ValueTask<TResponse?> PutAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return SendBodyForJsonAsync<TRequest, TResponse>(HttpMethod.Put, requestUri, body, cancellationToken);
    }

    public static ValueTask<TResponse?> PutAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default
    )
    {
        return PutAsync(CreateUri(requestUri), body, requestType, responseType, cancellationToken);
    }

    public static ValueTask<TResponse?> PutAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(requestType);
        ArgumentNullException.ThrowIfNull(responseType);
        return SendBodyForJsonAsync<TRequest, TResponse>(
            HttpMethod.Put,
            requestUri,
            body,
            requestType,
            responseType,
            cancellationToken
        );
    }

    public static Task<HttpResponseMessage> PatchAsync<TRequest>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return PatchAsync(CreateUri(requestUri), body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PatchAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return SendBodyAsync(HttpMethod.Patch, requestUri, body, cancellationToken);
    }

    public static Task<HttpResponseMessage> PatchAsync<TRequest>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default
    )
    {
        return PatchAsync(CreateUri(requestUri), body, requestType, cancellationToken);
    }

    public static Task<HttpResponseMessage> PatchAsync<TRequest>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(requestType);
        return SendBodyAsync(HttpMethod.Patch, requestUri, body, requestType, cancellationToken);
    }

    public static ValueTask<TResponse?> PatchAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return PatchAsync<TRequest, TResponse>(CreateUri(requestUri), body, cancellationToken);
    }

    public static ValueTask<TResponse?> PatchAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken = default
    )
    {
        return SendBodyForJsonAsync<TRequest, TResponse>(HttpMethod.Patch, requestUri, body, cancellationToken);
    }

    public static ValueTask<TResponse?> PatchAsync<TRequest, TResponse>(
        string requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default
    )
    {
        return PatchAsync(CreateUri(requestUri), body, requestType, responseType, cancellationToken);
    }

    public static ValueTask<TResponse?> PatchAsync<TRequest, TResponse>(
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken = default
    )
    {
        ArgumentNullException.ThrowIfNull(requestType);
        ArgumentNullException.ThrowIfNull(responseType);
        return SendBodyForJsonAsync<TRequest, TResponse>(
            HttpMethod.Patch,
            requestUri,
            body,
            requestType,
            responseType,
            cancellationToken
        );
    }

    private static Task<HttpResponseMessage> SendBodyAsync<TRequest>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        CancellationToken cancellationToken
    ) =>
        TrackOutboundOperation(operation =>
            SendBodyWorkerAsync(
                method,
                requestUri,
                body,
                HttpTypeRegistry.Get<TRequest>(),
                cancellationToken,
                operation.GenerationToken
            )
        );

    private static Task<HttpResponseMessage> SendBodyAsync<TRequest>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken
    ) =>
        TrackOutboundOperation(operation =>
            SendBodyWorkerAsync(method, requestUri, body, requestType, cancellationToken, operation.GenerationToken)
        );

    private static async Task<HttpResponseMessage> SendBodyWorkerAsync<TRequest>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        CancellationToken cancellationToken,
        CancellationToken generationToken
    )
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
                    requestBodyIsValidated: true
                )
                .ConfigureAwait(false);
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
        CancellationToken cancellationToken
    ) =>
        new(
            TrackOutboundOperation(operation =>
                SendBodyForJsonWorkerAsync(
                    method,
                    requestUri,
                    body,
                    HttpTypeRegistry.Get<TRequest>(),
                    HttpTypeRegistry.Get<TResponse>(),
                    cancellationToken,
                    operation.GenerationToken
                )
            )
        );

    private static ValueTask<TResponse?> SendBodyForJsonAsync<TRequest, TResponse>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken
    ) =>
        new(
            TrackOutboundOperation(operation =>
                SendBodyForJsonWorkerAsync(
                    method,
                    requestUri,
                    body,
                    requestType,
                    responseType,
                    cancellationToken,
                    operation.GenerationToken
                )
            )
        );

    private static async Task<TResponse?> SendBodyForJsonWorkerAsync<TRequest, TResponse>(
        HttpMethod method,
        Uri requestUri,
        TRequest body,
        JsonTypeInfo<TRequest> requestType,
        JsonTypeInfo<TResponse> responseType,
        CancellationToken cancellationToken,
        CancellationToken generationToken
    )
    {
        ArgumentNullException.ThrowIfNull(requestUri);
        HttpClientState state = Volatile.Read(ref s_state);
        using HttpRequestMessage request = CreateJsonRequest(method, requestUri, body, requestType, state.Options);
        return await SendJsonWorkerAsync(
                request,
                responseType,
                state,
                cancellationToken,
                generationToken,
                requestBodyIsValidated: true
            )
            .ConfigureAwait(false);
    }

    private static ValueTask<T?> SendWithoutBodyAsync<T>(
        HttpMethod method,
        Uri requestUri,
        CancellationToken cancellationToken
    ) =>
        new(
            TrackOutboundOperation(operation =>
                SendWithoutBodyWorkerAsync(
                    method,
                    requestUri,
                    HttpTypeRegistry.Get<T>(),
                    cancellationToken,
                    operation.GenerationToken
                )
            )
        );
}
#endif
