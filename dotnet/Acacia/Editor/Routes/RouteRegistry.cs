using System.Collections.Concurrent;
using System.Text.Json;

namespace Acacia.Editor.Routes;

internal sealed partial class RouteRegistry
{
    private readonly Dictionary<string, RouteEntry> _entries;

    public RouteRegistry(IEnumerable<RouteEntry> entries)
    {
        _entries = new(StringComparer.Ordinal);
        foreach (var entry in entries)
            if (!_entries.TryAdd(entry.Descriptor.Name, entry))
                throw new InvalidOperationException($"Multiple routes declare '{entry.Descriptor.Name}'");
    }

    public RouteDescriptor[] List() =>
        _entries
            .Values.Select(entry => entry.Descriptor)
            .OrderBy(entry => entry.Name, StringComparer.Ordinal)
            .ToArray();

    public RouteDeclaration[] Declarations =>
        List()
            .Select(entry => new RouteDeclaration(entry.Name, entry.Description, entry.Scope, entry.Kind, entry.Agent))
            .ToArray();

    private async Task<object> Invoke(string operation, JsonElement arguments, CancellationToken cancellation)
    {
        try
        {
            if (!_entries.TryGetValue(operation, out var entry))
                throw new RouteException("missing_tool", $"No route named '{operation}' is loaded");
            return new { value = await entry.Invoke(arguments, cancellation) };
        }
        catch (OperationCanceledException) when (cancellation.IsCancellationRequested)
        {
            return new { error = new { code = "cancelled", message = "Invocation cancelled" } };
        }
        catch (RouteException error)
        {
            return new { error = new { code = error.Code, message = error.Message } };
        }
        catch (Exception error)
        {
            return new { error = new { code = "tool_failed", message = error.Message } };
        }
    }

    private readonly Dictionary<string, Invocation> _pending = new(StringComparer.Ordinal);

    // Each invocation has its own context, so forgetting one leaves what it
    // awaits with nowhere to continue.
    private sealed record Invocation(Task<object> Task, CancellationTokenSource Cancellation, SessionContext Context)
    {
        public string? CancellationError { get; private set; }

        public void Cancel()
        {
            if (Cancellation.IsCancellationRequested)
                return;
            try
            {
                Cancellation.Cancel();
            }
            catch (Exception error)
            {
                CancellationError = error.Message;
            }
        }
    }

    public object Call(string operation, JsonElement arguments)
    {
        var id = arguments.GetProperty("id").GetString() ?? throw new JsonException("Missing invocation id");
        if (operation == "routeStart")
        {
            if (_pending.ContainsKey(id))
                throw new InvalidOperationException("Invocation already exists");
            var call = arguments.GetProperty("call");
            var name = call.GetProperty("operation").GetString() ?? throw new JsonException("Missing route name");
            var args = call.TryGetProperty("args", out var value)
                ? value.Clone()
                : JsonSerializer.SerializeToElement(new { });
            var cancellation = new CancellationTokenSource();
            var context = new SessionContext();
            Task<object>? task = null;
            context.Run(() => task = Invoke(name, args, cancellation.Token));
            _pending.Add(id, new(task!, cancellation, context));
        }
        if (!_pending.TryGetValue(id, out var invocation))
            throw new InvalidOperationException("Invocation is no longer pending");
        if (operation == "routeAbandon")
        {
            // The handler may still read its token, so the source stays undisposed.
            _pending.Remove(id);
            return new
            {
                status = "complete",
                outcome = new
                {
                    error = new
                    {
                        code = "abandoned",
                        message = "The invocation ignored cancellation and was abandoned",
                    },
                },
            };
        }
        if (operation == "routeCancel")
            invocation.Context.Run(invocation.Cancel);
        invocation.Context.Pump();
        if (!invocation.Task.IsCompleted)
            return new { status = "pending" };
        _pending.Remove(id);
        invocation.Cancellation.Dispose();
        var outcome = invocation.CancellationError is { } message
            ? new { error = new { code = "cancellation_failed", message } }
            : invocation.Task.GetAwaiter().GetResult();
        return new { status = "complete", outcome };
    }

    // A cooperative cancellation can require several host ticks. Keep the
    // session and its load context intact until every task has settled.
    public bool TryStop()
    {
        if (_pending.Count == 0)
            return true;
        foreach (var invocation in _pending.Values.ToArray())
        {
            invocation.Context.Run(invocation.Cancel);
            invocation.Context.Pump();
        }
        if (_pending.Values.Any(invocation => !invocation.Task.IsCompleted))
            return false;
        foreach (var invocation in _pending.Values)
            invocation.Cancellation.Dispose();
        _pending.Clear();
        return true;
    }

    private sealed class SessionContext : SynchronizationContext
    {
        private readonly int _thread = Environment.CurrentManagedThreadId;
        private readonly ConcurrentQueue<(SendOrPostCallback Callback, object? State)> _ready = new();

        public override void Post(SendOrPostCallback d, object? state) => _ready.Enqueue((d, state));

        public override void Send(SendOrPostCallback d, object? state) => Run(() => d(state));

        public override SynchronizationContext CreateCopy() => this;

        public void Run(Action action)
        {
            if (Environment.CurrentManagedThreadId != _thread)
                throw new InvalidOperationException("Route continuations must run on their owning session thread");
            var previous = Current;
            SetSynchronizationContext(this);
            try
            {
                action();
            }
            finally
            {
                SetSynchronizationContext(previous);
            }
        }

        public void Pump()
        {
            // Only drain the work present at the start, with a per-tick bound.
            // A handler that repeatedly yields cannot monopolize the editor.
            var count = Math.Min(_ready.Count, 64);
            for (var index = 0; index < count && _ready.TryDequeue(out var work); index++)
                Run(() => work.Callback(work.State));
        }
    }
}
