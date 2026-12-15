using Acacia.Engine.Networking;

namespace Acacia.Engine.Tests;

internal static class ManagedWebSocketCloseWorkload
{
    private static readonly TimeSpan CorrectnessDeadline = TimeSpan.FromSeconds(10);

    internal static Task StopAsync(Action<Action>? measure = null) =>
        Task.Run(() => StopCoreAsync(measure)).WaitAsync(CorrectnessDeadline);

    private static async Task StopCoreAsync(Action<Action>? measure)
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var socket = new HangingCloseWebSocket();
        var peer = new ClientId(59);
        backend.AttachPeerForTesting(peer, socket);
        backend.Disconnect(peer);
        await socket.CloseEntered.WaitAsync(TimeSpan.FromSeconds(2));

        if (measure is null)
            backend.Stop();
        else
            measure(backend.Stop);

        Require(socket.AbortCalled, "Stop aborts the hanging close.");
        Require(backend.IsQuiescedForPlayExit, "Stop quiesces Play exit.");
        Require(backend.WaitForPlayExitQuiescence(), "Play exit has no pending work.");
        Require(backend.ConnectionsSnapshot().Count == 0, "Stop removes every peer.");
        Require(backend.PendingOutboundSendCount == 0, "Stop releases queued sends.");
        Require(backend.PendingOutboundFrameBytes == 0, "Stop releases queued bytes.");
        await UntilAsync(() => socket.CloseCancellationObserved);
        var events = new NetLifecycleEvent[4];
        Require(backend.DrainEvents(events) == 0, "Stop leaves no disconnect event.");
    }

    internal static Task DisconnectAsync(Func<Func<Task>, Task>? measure = null) =>
        Task.Run(() => DisconnectCoreAsync(measure)).WaitAsync(CorrectnessDeadline);

    private static async Task DisconnectCoreAsync(Func<Func<Task>, Task>? measure)
    {
        using var backend = new ManagedWebSocketNetBackend();
        using var socket = new HangingCloseWebSocket();
        var peer = new ClientId(71);
        backend.AttachPeerForTesting(peer, socket);

        async Task Disconnect()
        {
            await Task.WhenAll(Enumerable.Range(0, 8)
                .Select(_ => Task.Run(() => backend.Disconnect(peer))));
            await socket.CloseEntered.WaitAsync(TimeSpan.FromSeconds(2));
            await UntilAsync(() => backend.ConnectionsSnapshot().Count == 0);
        }

        if (measure is null)
            await Disconnect();
        else
            await measure(Disconnect);

        Require(socket.CloseOutputCallCount == 1, "Concurrent disconnect closes the peer once.");
        Require(socket.CloseCancellationObserved, "The hanging handshake observes cancellation.");
        Require(socket.AbortCalled, "Disconnect aborts the hanging close.");
        var events = new NetLifecycleEvent[4];
        Require(backend.DrainEvents(events) == 1, "Disconnect reports exactly one event.");
        Require(events[0].Kind == NetLifecycleEventKind.Disconnected, "The event is a disconnect.");
        Require(events[0].DisconnectReason == 0, "The reason is ClosedByPeer.");
        Require(backend.DrainEvents(events) == 0, "The disconnect event is not duplicated.");
    }

    private static async Task UntilAsync(Func<bool> predicate)
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(2));
        while (!predicate())
            await Task.Delay(5, timeout.Token);
    }

    private static void Require(bool condition, string message)
    {
        if (!condition)
            throw new InvalidOperationException(message);
    }
}
