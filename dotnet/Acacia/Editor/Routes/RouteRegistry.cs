using System.Text.Json;

namespace Acacia.Editor.Routes;

internal sealed partial class RouteRegistry
{
    private readonly Dictionary<string, RouteEntry> _entries;
    private readonly EditorSessionContext _context;

    public RouteRegistry(IEnumerable<RouteEntry> entries, EditorSessionContext context)
    {
        _context = context;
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

    private sealed record Invocation(Task<object> Task, CancellationTokenSource Cancellation)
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
            Task<object>? task = null;
            _context.Run(() => task = Invoke(name, args, cancellation.Token));
            _pending.Add(id, new(task!, cancellation));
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
            _context.Run(invocation.Cancel);
        _context.Pump();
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
        foreach (var invocation in _pending.Values)
            _context.Run(invocation.Cancel);
        _context.Pump();
        if (_pending.Values.Any(invocation => !invocation.Task.IsCompleted))
            return false;
        foreach (var invocation in _pending.Values)
            invocation.Cancellation.Dispose();
        _pending.Clear();
        return true;
    }
}
