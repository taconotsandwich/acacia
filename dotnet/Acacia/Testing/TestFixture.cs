using System.Text.Json.Serialization.Metadata;
using Acacia.Engine;

namespace Acacia.Testing;

public sealed class TestFixture
{
    private readonly Func<string, Node> _resolve;
    private readonly Func<CancellationToken> _cancellationToken;
    private readonly Action _requireOwningThread;

    internal TestFixture(
        Func<string, Node> resolve,
        Func<CancellationToken> cancellationToken,
        Action requireOwningThread
    )
    {
        _resolve = resolve;
        _cancellationToken = cancellationToken;
        _requireOwningThread = requireOwningThread;
    }

    public Node Node(string alias)
    {
        _requireOwningThread();
        _cancellationToken().ThrowIfCancellationRequested();
        ArgumentException.ThrowIfNullOrWhiteSpace(alias);
        return _resolve(alias);
    }
}
