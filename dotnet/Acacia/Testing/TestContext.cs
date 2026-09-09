using Acacia.Engine;

namespace Acacia.Testing;

public sealed class TestContext
{
    private readonly Func<(ulong Frame, ulong FixedTick)> _clock;
    private readonly int _ownerThreadId = Environment.CurrentManagedThreadId;
    private readonly CancellationToken _cancellationToken;
    private bool _tearingDown;

    public TestContext(
        Func<string, Node> resolveFixtureNode,
        Func<(ulong Frame, ulong FixedTick)> clock,
        CancellationToken cancellationToken = default)
    {
        ArgumentNullException.ThrowIfNull(resolveFixtureNode);
        ArgumentNullException.ThrowIfNull(clock);
        _clock = clock;
        _cancellationToken = cancellationToken;
        Fixture = new TestFixture(resolveFixtureNode, () => CancellationToken, RequireOwningThread);
        Wait = new TestWait(() => CancellationToken, RequireOwningThread);
    }

    public TestFixture Fixture { get; }
    public TestWait Wait { get; }
    public CancellationToken CancellationToken => _tearingDown ? default : _cancellationToken;
    public ulong Frame => _clock().Frame;
    public ulong FixedTick => _clock().FixedTick;
    internal void BeginTeardown() => _tearingDown = true;
    internal bool CancellationRequested => _cancellationToken.IsCancellationRequested;

    private void RequireOwningThread()
    {
        if (Environment.CurrentManagedThreadId != _ownerThreadId)
            throw new InvalidOperationException("Test runtime operations must be issued from an engine callback on the owning thread.");
    }
}

public sealed class TestFixture
{
    private readonly Func<string, Node> _resolve;
    private readonly Func<CancellationToken> _cancellationToken;
    private readonly Action _requireOwningThread;

    internal TestFixture(Func<string, Node> resolve, Func<CancellationToken> cancellationToken, Action requireOwningThread)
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

public sealed class TestWait
{
    private readonly Func<CancellationToken> _cancellationToken;
    private readonly Action _requireOwningThread;

    internal TestWait(Func<CancellationToken> cancellationToken, Action requireOwningThread)
    {
        _cancellationToken = cancellationToken;
        _requireOwningThread = requireOwningThread;
    }

    public async Task Frames(int count)
    {
        _requireOwningThread();
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        CancellationToken cancellationToken = _cancellationToken();
        cancellationToken.ThrowIfCancellationRequested();
        for (int index = 0; index < count; index++)
        {
            await Engine.Acacia.NextFrame(cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
        }
    }

    public async Task FixedTicks(int count)
    {
        _requireOwningThread();
        ArgumentOutOfRangeException.ThrowIfNegative(count);
        CancellationToken cancellationToken = _cancellationToken();
        cancellationToken.ThrowIfCancellationRequested();
        for (int index = 0; index < count; index++)
        {
            await Engine.Acacia.NextFixedUpdate(cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
        }
    }
}
