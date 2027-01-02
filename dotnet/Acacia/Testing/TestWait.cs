using Acacia.Engine;

namespace Acacia.Testing;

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
            await Wait.NextFrame(cancellationToken);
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
            await Wait.NextFixedUpdate(cancellationToken);
            cancellationToken.ThrowIfCancellationRequested();
        }
    }
}
