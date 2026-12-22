namespace Acacia.Editor;

internal sealed class EditorHostBridge : IEditorBridge
{
    private readonly IEditorHost _host;
    private readonly int _ownerThread = Environment.CurrentManagedThreadId;
    private bool _retired;

    internal void Retire() => _retired = true;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || (ACACIA_ENGINE_PACKAGE_ACACIA_UI && ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING)
    /// <summary>
    /// The managers that keep what the session's editor code registered. A registration hands them a delegate, which
    /// no route carries, so it calls them directly, on the thread the routes are held to.
    /// </summary>
    internal NativeEditorHost NativeHost
    {
        get
        {
            VerifyAccess();
            return _host as NativeEditorHost ?? throw new EditorBridgeUnavailableException();
        }
    }
#endif

    private void VerifyAccess()
    {
        if (_retired || Environment.CurrentManagedThreadId != _ownerThread)
            throw new EditorBridgeUnavailableException("Editor access requires the active session's owning thread");
    }

    public EditorHostBridge(IEditorHost host)
    {
        _host = host ?? throw new ArgumentNullException(nameof(host));
    }

    public T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        VerifyAccess();
        var response = _host.Dispatch(new EditorHostRequest(api, arguments, typeof(T)));
        ThrowIfFailed(response);
        if (response.Value is T typed)
        {
            return typed;
        }

        if (response.Value is null && default(T) is null)
        {
            return default!;
        }

        throw new InvalidOperationException(
            $"Editor host route '{api}' returned {response.Value?.GetType().FullName ?? "null"} for requested type "
                + $"{typeof(T).FullName}."
        );
    }

    public void Invoke(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        VerifyAccess();
        var response = _host.Dispatch(new EditorHostRequest(api, arguments, ExpectedResultType: null));
        ThrowIfFailed(response);
    }

    private static void ThrowIfFailed(EditorHostResponse response)
    {
        if (response.Error is null)
        {
            return;
        }

        throw response.Error.Kind switch
        {
            EditorHostErrorKind.MissingRoute => new EditorBridgeUnavailableException(response.Error.Message),
            EditorHostErrorKind.InvalidArguments => new ArgumentException(response.Error.Message),
            EditorHostErrorKind.InvalidReturnType => new InvalidOperationException(response.Error.Message),
            EditorHostErrorKind.HostFailure => new InvalidOperationException(response.Error.Message),
            _ => new InvalidOperationException(response.Error.Message),
        };
    }
}
