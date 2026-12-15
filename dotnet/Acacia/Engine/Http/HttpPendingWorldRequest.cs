#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

namespace Acacia.Engine.Http;

internal sealed class HttpPendingWorldRequest
{
    internal HttpPendingWorldRequest(HttpContext context, WorldHttpHandler handler)
    {
        Context = context;
        Handler = handler;
        Completion = new TaskCompletionSource<HttpResult>(TaskCreationOptions.RunContinuationsAsynchronously);
    }

    internal HttpContext Context { get; }
    internal WorldHttpHandler Handler { get; }
    internal TaskCompletionSource<HttpResult> Completion { get; }
    internal LinkedListNode<HttpPendingWorldRequest>? Node { get; set; }
    internal CancellationTokenRegistration Cancellation { get; set; }
}
#endif
