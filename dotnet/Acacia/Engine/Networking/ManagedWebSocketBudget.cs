namespace Acacia.Engine.Networking;

internal sealed class ManagedWebSocketBudget
{
    private readonly object _lock = new();
    private readonly int _maximumOutboundCount;
    private readonly int _maximumOutboundBytes;
    private readonly int _maximumFragmentedReceiveBytes;
    private int _outboundCount;
    private int _outboundBytes;
    private int _fragmentedReceiveBytes;

    internal ManagedWebSocketBudget(
        int maximumOutboundCount,
        int maximumOutboundBytes,
        int maximumFragmentedReceiveBytes
    )
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maximumOutboundCount);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maximumOutboundBytes);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(maximumFragmentedReceiveBytes);
        _maximumOutboundCount = maximumOutboundCount;
        _maximumOutboundBytes = maximumOutboundBytes;
        _maximumFragmentedReceiveBytes = maximumFragmentedReceiveBytes;
    }

    internal bool TryReserveOutbound(int recipientCount, int frameBytes)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(recipientCount);
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(frameBytes);
        lock (_lock)
        {
            if (
                recipientCount > _maximumOutboundCount - _outboundCount
                || frameBytes > _maximumOutboundBytes - _outboundBytes
            )
            {
                return false;
            }
            _outboundCount += recipientCount;
            _outboundBytes += frameBytes;
            return true;
        }
    }

    internal void ReleaseOutboundRecipient(int frameBytes, bool releaseFrame)
    {
        lock (_lock)
        {
            if (_outboundCount <= 0)
                throw new InvalidOperationException("WebSocket outbound count accounting underflowed.");
            _outboundCount--;
            if (!releaseFrame)
                return;
            if (frameBytes <= 0 || frameBytes > _outboundBytes)
                throw new InvalidOperationException("WebSocket outbound byte accounting underflowed.");
            _outboundBytes -= frameBytes;
        }
    }

    internal bool TryReserveFragmentedReceive(int bytes)
    {
        ArgumentOutOfRangeException.ThrowIfNegativeOrZero(bytes);
        lock (_lock)
        {
            if (bytes > _maximumFragmentedReceiveBytes - _fragmentedReceiveBytes)
                return false;
            _fragmentedReceiveBytes += bytes;
            return true;
        }
    }

    internal void ReleaseFragmentedReceive(int bytes)
    {
        if (bytes == 0)
            return;
        lock (_lock)
        {
            if (bytes < 0 || bytes > _fragmentedReceiveBytes)
                throw new InvalidOperationException("WebSocket receive byte accounting underflowed.");
            _fragmentedReceiveBytes -= bytes;
        }
    }

    internal int OutboundCount
    {
        get
        {
            lock (_lock)
                return _outboundCount;
        }
    }

    internal int OutboundBytes
    {
        get
        {
            lock (_lock)
                return _outboundBytes;
        }
    }

    internal int FragmentedReceiveBytes
    {
        get
        {
            lock (_lock)
                return _fragmentedReceiveBytes;
        }
    }
}
