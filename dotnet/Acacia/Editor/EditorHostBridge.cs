namespace Acacia.Editor;

internal sealed record EditorHostRequest(
    string Api,
    IReadOnlyDictionary<string, object?> Arguments,
    Type? ExpectedResultType)
{
    internal T RequiredArgument<T>(string name)
    {
        if (!Arguments.TryGetValue(name, out var value))
        {
            throw new ArgumentException($"Editor host route '{Api}' requires argument '{name}'.");
        }

        if (value is T typed)
        {
            return typed;
        }

        throw new ArgumentException(
            $"Editor host route '{Api}' expected argument '{name}' to be {typeof(T).FullName}.");
    }
}

internal enum EditorHostErrorKind
{
    MissingRoute,
    InvalidArguments,
    InvalidReturnType,
    HostFailure,
}

internal sealed record EditorHostError(
    EditorHostErrorKind Kind,
    string Message);

internal sealed record EditorHostResponse(
    object? Value,
    EditorHostError? Error)
{
    public static EditorHostResponse Success(object? value = null) => new(value, Error: null);

    public static EditorHostResponse Failure(EditorHostErrorKind kind, string message) =>
        new(Value: null, new EditorHostError(kind, message));
}

internal interface IEditorHost
{
    EditorHostResponse Dispatch(EditorHostRequest request);
}

internal sealed class EditorHostBridge : IEditorBridge
{
    private readonly IEditorHost host;
    private readonly int ownerThread = Environment.CurrentManagedThreadId;
    private bool retired;

    internal void Retire() => retired = true;

    private void VerifyAccess()
    {
        if (retired || Environment.CurrentManagedThreadId != ownerThread)
            throw new EditorBridgeUnavailableException("Editor access requires the active session's owning thread");
    }

    public EditorHostBridge(IEditorHost host)
    {
        this.host = host ?? throw new ArgumentNullException(nameof(host));
    }

    public T Invoke<T>(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        VerifyAccess();
        var response = host.Dispatch(new EditorHostRequest(api, arguments, typeof(T)));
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
            $"Editor host route '{api}' returned {response.Value?.GetType().FullName ?? "null"} for requested type {typeof(T).FullName}.");
    }

    public void Invoke(string api, IReadOnlyDictionary<string, object?> arguments)
    {
        VerifyAccess();
        var response = host.Dispatch(new EditorHostRequest(api, arguments, ExpectedResultType: null));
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
