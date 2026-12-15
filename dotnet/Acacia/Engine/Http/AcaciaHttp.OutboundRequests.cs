#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Net.Http.Headers;
using System.Runtime.Loader;
using System.Text.Json;
using System.Text.Json.Serialization.Metadata;

namespace Acacia.Engine.Http;

public static partial class AcaciaHttp
{
    private static ValueTask<T?> SendWithoutBodyAsync<T>(
        HttpMethod method,
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken
    ) =>
        new(
            TrackOutboundOperation(operation =>
                SendWithoutBodyWorkerAsync(
                    method,
                    requestUri,
                    responseType,
                    cancellationToken,
                    operation.GenerationToken
                )
            )
        );

    private static async Task<T?> SendWithoutBodyWorkerAsync<T>(
        HttpMethod method,
        Uri requestUri,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken,
        CancellationToken generationToken
    )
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
                requestBodyIsValidated: false
            )
            .ConfigureAwait(false);
    }

    private static ValueTask<T?> SendJsonAsync<T>(HttpRequestMessage request, CancellationToken cancellationToken) =>
        new(
            TrackOutboundOperation(operation =>
                SendJsonWorkerAsync(
                    request,
                    HttpTypeRegistry.Get<T>(),
                    Volatile.Read(ref s_state),
                    cancellationToken,
                    operation.GenerationToken,
                    requestBodyIsValidated: false
                )
            )
        );

    private static ValueTask<T?> SendJsonAsync<T>(
        HttpRequestMessage request,
        JsonTypeInfo<T> responseType,
        CancellationToken cancellationToken
    ) =>
        new(
            TrackOutboundOperation(operation =>
                SendJsonWorkerAsync(
                    request,
                    responseType,
                    Volatile.Read(ref s_state),
                    cancellationToken,
                    operation.GenerationToken,
                    requestBodyIsValidated: false
                )
            )
        );

    private static async Task<T?> SendJsonWorkerAsync<T>(
        HttpRequestMessage request,
        JsonTypeInfo<T> responseType,
        HttpClientState state,
        CancellationToken cancellationToken,
        CancellationToken generationToken,
        bool requestBodyIsValidated
    )
    {
        ArgumentNullException.ThrowIfNull(request);
        using HttpResponseMessage response = await SendBoundedWorkerAsync(
                request,
                state,
                cancellationToken,
                generationToken,
                requestBodyIsValidated
            )
            .ConfigureAwait(false);
        ThrowIfOperationCanceled(cancellationToken, generationToken);
        if (!response.IsSuccessStatusCode)
        {
            throw new AcaciaHttpException(
                AcaciaHttpError.NonSuccessStatus,
                $"HTTP request failed with status {(int)response.StatusCode}.",
                response.StatusCode
            );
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
                exception
            );
        }
    }

    private static HttpRequestMessage CreateJsonRequest<T>(
        HttpMethod method,
        Uri requestUri,
        T body,
        JsonTypeInfo<T> requestType,
        AcaciaHttpOptions options
    )
    {
        byte[] payload = HttpTypeRegistry.Serialize(body, requestType);
        int maximumBodyBytes = options.MaxRequestBodyBytes;
        if (payload.Length > maximumBodyBytes)
        {
            throw new AcaciaHttpException(
                AcaciaHttpError.RequestTooLarge,
                $"HTTP request body exceeds the configured {maximumBodyBytes}-byte limit."
            );
        }
        var content = new ByteArrayContent(payload);
        content.Headers.ContentType = new MediaTypeHeaderValue("application/json") { CharSet = "utf-8" };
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
            if (
                current.GameplayOwner is not null
                && current.GameplayOwner.TryGetTarget(out AssemblyLoadContext? owner)
                && ReferenceEquals(owner, context)
            )
            {
                Volatile.Write(ref s_state, s_hostState);
            }
        }
    }

    private static Task<HttpResponseMessage> SendOwnedRequestAsync(
        HttpMethod method,
        Uri requestUri,
        CancellationToken cancellationToken
    ) =>
        TrackOutboundOperation(operation =>
            SendOwnedRequestWorkerAsync(method, requestUri, cancellationToken, operation.GenerationToken)
        );

    private static async Task<HttpResponseMessage> SendOwnedRequestWorkerAsync(
        HttpMethod method,
        Uri requestUri,
        CancellationToken cancellationToken,
        CancellationToken generationToken
    )
    {
        using var request = new HttpRequestMessage(method, requestUri);
        return await SendBoundedWorkerAsync(request, Volatile.Read(ref s_state), cancellationToken, generationToken)
            .ConfigureAwait(false);
    }

    private static async Task<HttpResponseMessage> SendBoundedWorkerAsync(
        HttpRequestMessage request,
        HttpClientState state,
        CancellationToken cancellationToken,
        CancellationToken generationToken,
        bool requestBodyIsValidated = false
    )
    {
        HttpContent? originalRequestContent = request.Content;
        ByteArrayContent? bufferedRequestContent = null;
        HttpResponseMessage? response = null;
        using var timeout = CancellationTokenSource.CreateLinkedTokenSource(cancellationToken, generationToken);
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
                        timeout.Token
                    )
                    .ConfigureAwait(false);
                bufferedRequestContent = CreateBufferedContent(requestBody, originalRequestContent.Headers);
                request.Content = bufferedRequestContent;
            }

            response = await state
                .Client.SendAsync(request, HttpCompletionOption.ResponseHeadersRead, timeout.Token)
                .ConfigureAwait(false);
            HttpContent originalResponseContent = response.Content;
            byte[] responseBody = await ReadBoundedAsync(
                    originalResponseContent,
                    state.Options.MaxResponseBodyBytes,
                    AcaciaHttpError.ResponseTooLarge,
                    "response",
                    timeout.Token
                )
                .ConfigureAwait(false);
            ByteArrayContent bufferedResponseContent = CreateBufferedContent(
                responseBody,
                originalResponseContent.Headers
            );
            response.Content = bufferedResponseContent;
            originalResponseContent.Dispose();

            HttpResponseMessage completed = response;
            response = null;
            return completed;
        }
        catch (OperationCanceledException exception) when (cancellationToken.IsCancellationRequested)
        {
            throw new OperationCanceledException(exception.Message, exception, cancellationToken);
        }
        catch (OperationCanceledException exception) when (generationToken.IsCancellationRequested)
        {
            throw new OperationCanceledException(exception.Message, exception, generationToken);
        }
        catch (OperationCanceledException exception)
            when (timeout.IsCancellationRequested
                && !cancellationToken.IsCancellationRequested
                && !generationToken.IsCancellationRequested
            )
        {
            throw new AcaciaHttpException(
                AcaciaHttpError.Timeout,
                "HTTP request exceeded its configured timeout.",
                innerException: exception
            );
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

    private static void ThrowIfOperationCanceled(CancellationToken cancellationToken, CancellationToken generationToken)
    {
        cancellationToken.ThrowIfCancellationRequested();
        generationToken.ThrowIfCancellationRequested();
    }

    private static Task<T> TrackOutboundOperation<T>(Func<OutboundOperation, Task<T>> workerFactory)
    {
        ArgumentNullException.ThrowIfNull(workerFactory);
        OutboundOperation operation = BeginOutboundOperation();
        try
        {
            var completion = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
            Task<T> worker = workerFactory(operation)
                ?? throw new InvalidOperationException("Outbound HTTP worker creation returned null.");
            var publicationState = new OutboundPublication<T>(completion, operation);
            Task publication = worker.ContinueWith(
                static (completed, state) =>
                {
                    var publication = (OutboundPublication<T>)state!;
                    using OutboundPublicationLease? lease = publication.Operation.TryBeginPublication();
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
                TaskScheduler.Default
            );
            _ = publication.ContinueWith(
                ReleaseTrackedOperation,
                operation,
                CancellationToken.None,
                TaskContinuationOptions.ExecuteSynchronously,
                TaskScheduler.Default
            );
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
        OutboundPublicationLease lease
    )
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
                                "A canceled HTTP worker completed without cancellation."
                            );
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
}
#endif
