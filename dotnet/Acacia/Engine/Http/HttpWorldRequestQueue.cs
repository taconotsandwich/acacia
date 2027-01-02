#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP_SERVER

using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Http;

internal sealed class HttpWorldRequestQueue
{
    private readonly object _sync = new();
    private readonly int _capacity;
    private readonly LinkedList<HttpPendingWorldRequest> _pending = new();
    private HttpResult _closedResult = HttpResults.ServiceUnavailable();
    private bool _closed;

    internal HttpWorldRequestQueue(int capacity)
    {
        _capacity = capacity;
    }

    internal ValueTask<HttpResult> Enqueue(
        HttpContext context,
        WorldHttpHandler handler,
        CancellationToken cancellationToken
    )
    {
        var pending = new HttpPendingWorldRequest(context, handler);
        lock (_sync)
        {
            if (_closed)
                return ValueTask.FromResult(_closedResult);
            if (cancellationToken.IsCancellationRequested)
                return ValueTask.FromResult(HttpResults.Status(504));
            if (_pending.Count >= _capacity)
                return ValueTask.FromResult(HttpResults.TooManyRequests());
            pending.Node = _pending.AddLast(pending);
        }

        pending.Cancellation = cancellationToken.Register(
            static state =>
            {
                var entry = ((HttpWorldRequestQueue Queue, HttpPendingWorldRequest Pending))state!;
                entry.Queue.Cancel(entry.Pending, HttpResults.Status(504));
            },
            (this, pending)
        );
        return new ValueTask<HttpResult>(pending.Completion.Task);
    }

    internal int Pump(int maxRequests, long maxBytes)
    {
        int handled = 0;
        long workBytes = 0;
        while (handled < maxRequests)
        {
            HttpPendingWorldRequest? pending;
            lock (_sync)
            {
                LinkedListNode<HttpPendingWorldRequest>? node = _pending.First;
                if (node is null)
                    break;
                long requestBytes = node.Value.Context.Request.Body.Length;
                if (requestBytes > maxBytes - workBytes)
                    break;
                _pending.Remove(node);
                pending = node.Value;
                pending.Node = null;
            }

            pending.Cancellation.Dispose();
            workBytes = checked(workBytes + pending.Context.Request.Body.Length);
            if (!pending.Completion.Task.IsCompleted)
            {
                try
                {
                    using HttpHandlerExecutionScope scope = HttpHandlerExecutionScope.Enter();
                    HttpResult result = pending.Handler(pending.Context) ?? HttpResults.InternalServerError();
                    workBytes = checked(workBytes + result.Body.Length);
                    pending.Completion.TrySetResult(result);
                }
                catch (Exception exception) when (ScriptBridge.IsDispatchFatal(exception))
                {
                    pending.Completion.TrySetResult(HttpResults.InternalServerError());
                    throw;
                }
                catch (Exception exception) when (!ScriptBridge.IsDispatchFatal(exception))
                {
                    pending.Completion.TrySetResult(HttpResults.InternalServerError());
                }
            }
            handled++;
            if (workBytes >= maxBytes)
                break;
        }
        return handled;
    }

    internal void CancelAll(HttpResult result)
    {
        HttpPendingWorldRequest[] pending;
        lock (_sync)
        {
            _closed = true;
            _closedResult = result;
            pending = _pending.ToArray();
            _pending.Clear();
            foreach (HttpPendingWorldRequest request in pending)
                request.Node = null;
        }

        foreach (HttpPendingWorldRequest request in pending)
        {
            request.Cancellation.Dispose();
            request.Completion.TrySetResult(result);
        }
    }

    private void Cancel(HttpPendingWorldRequest pending, HttpResult result)
    {
        lock (_sync)
        {
            if (pending.Node is not null)
            {
                _pending.Remove(pending.Node);
                pending.Node = null;
            }
        }
        pending.Completion.TrySetResult(result);
    }
}
#endif
