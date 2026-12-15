using System.Net.WebSockets;

namespace Acacia.Engine.Tests;

internal sealed class HangingCloseWebSocket : WebSocket
{
    private WebSocketState _state = WebSocketState.Open;
    private readonly TaskCompletionSource<bool> _closeEntered = new(
        TaskCreationOptions.RunContinuationsAsynchronously);
    private int _closeOutputCallCount;
    private int _sendCallCount;

    public override WebSocketCloseStatus? CloseStatus => null;
    public override string? CloseStatusDescription => null;
    public override WebSocketState State => _state;
    public override string? SubProtocol => null;
    internal bool AbortCalled { get; private set; }
    internal bool CloseCancellationObserved { get; private set; }
    internal int CloseOutputCallCount => Volatile.Read(ref _closeOutputCallCount);
    internal int SendCallCount => Volatile.Read(ref _sendCallCount);
    internal Task CloseEntered => _closeEntered.Task;

    public override void Abort()
    {
        AbortCalled = true;
        _state = WebSocketState.Aborted;
    }

    public override Task CloseAsync(
        WebSocketCloseStatus closeStatus,
        string? statusDescription,
        CancellationToken cancellationToken) =>
        CloseOutputAsync(closeStatus, statusDescription, cancellationToken);

    public override async Task CloseOutputAsync(
        WebSocketCloseStatus closeStatus,
        string? statusDescription,
        CancellationToken cancellationToken)
    {
        Interlocked.Increment(ref _closeOutputCallCount);
        _closeEntered.TrySetResult(true);
        try
        {
            await Task.Delay(Timeout.InfiniteTimeSpan, cancellationToken);
        }
        finally
        {
            CloseCancellationObserved = cancellationToken.IsCancellationRequested;
        }
    }

    public override void Dispose() => _state = WebSocketState.Closed;

    public override Task<WebSocketReceiveResult> ReceiveAsync(
        ArraySegment<byte> buffer,
        CancellationToken cancellationToken) =>
        Task.FromException<WebSocketReceiveResult>(new NotSupportedException());

    public override Task SendAsync(
        ArraySegment<byte> buffer,
        WebSocketMessageType messageType,
        bool endOfMessage,
        CancellationToken cancellationToken)
    {
        Interlocked.Increment(ref _sendCallCount);
        return Task.FromException(new NotSupportedException());
    }
}
