namespace Acacia.Editor;

/// <summary>
/// Per-session registry of managed route handlers owned by loaded editor code.
/// </summary>
internal sealed class ManagedEditorRouteHost
{
    private sealed record Registration(
        string Owner,
        Func<IReadOnlyDictionary<string, EditorHostWireValue>, EditorHostResponse> Handler
    );

    private readonly Dictionary<string, Registration> _routes = new(StringComparer.Ordinal);
    private readonly Dictionary<string, string> _unloadedOwners = new(StringComparer.Ordinal);

    internal bool Accepts(string api) => _routes.ContainsKey(api) || _unloadedOwners.ContainsKey(api);

    internal void Register(
        string api,
        string owner,
        Func<IReadOnlyDictionary<string, EditorHostWireValue>, EditorHostResponse> handler
    )
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(api);
        ArgumentException.ThrowIfNullOrWhiteSpace(owner);
        ArgumentNullException.ThrowIfNull(handler);
        if (_routes.TryGetValue(api, out var existing))
        {
            throw new InvalidOperationException(
                $"Managed route '{api}' is already registered by '{existing.Owner}' "
                    + $"and cannot also be registered by '{owner}'."
            );
        }

        _routes.Add(api, new Registration(owner, handler));
        _unloadedOwners.Remove(api);
    }

    internal bool Unregister(string api, string owner)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(api);
        ArgumentException.ThrowIfNullOrWhiteSpace(owner);
        if (
            !_routes.TryGetValue(api, out var existing)
            || !string.Equals(existing.Owner, owner, StringComparison.Ordinal)
        )
        {
            return false;
        }

        _routes.Remove(api);
        _unloadedOwners[api] = owner;
        return true;
    }

    internal void UnregisterOwner(string owner)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(owner);
        var owned = _routes
            .Where(entry => string.Equals(entry.Value.Owner, owner, StringComparison.Ordinal))
            .Select(entry => entry.Key)
            .ToArray();
        foreach (var api in owned)
        {
            _routes.Remove(api);
            _unloadedOwners[api] = owner;
        }
    }

    internal bool TryDispatch(EditorHostRequest request, out EditorHostResponse response)
    {
        if (_routes.TryGetValue(request.Api, out var registration))
        {
            response = Invoke(request, registration.Handler);
            return true;
        }

        if (_unloadedOwners.TryGetValue(request.Api, out var owner))
        {
            response = EditorHostResponse.Failure(
                EditorHostErrorKind.State,
                $"Managed route '{request.Api}' is unavailable because its handler '{owner}' has unloaded."
            );
            return true;
        }

        response = EditorHostResponse.Success();
        return false;
    }

    internal static EditorHostWireValue RequiredArgument(
        IReadOnlyDictionary<string, EditorHostWireValue> arguments,
        string name
    ) =>
        arguments.TryGetValue(name, out var value)
            ? value
            : throw new ArgumentException($"Missing required route argument '{name}'.", name);

    private static EditorHostResponse Invoke(
        EditorHostRequest request,
        Func<IReadOnlyDictionary<string, EditorHostWireValue>, EditorHostResponse> handler
    )
    {
        try
        {
            var wireArguments = NativeEditorHostWire.ToWireArguments(request.Arguments, entities: null);
            return handler(wireArguments);
        }
        catch (EditorBridgeUnavailableException ex)
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.MissingRoute, ex.Message);
        }
        catch (EditorHostException ex)
        {
            return EditorHostResponse.Failure(ex.Kind, ex.Message);
        }
        catch (Exception ex)
            when (ex is ArgumentException or KeyNotFoundException or OverflowException or FormatException)
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.InvalidArguments, ex.Message);
        }
        catch (InvalidOperationException ex)
        {
            return EditorHostResponse.Failure(EditorHostErrorKind.State, ex.Message);
        }
    }
}
