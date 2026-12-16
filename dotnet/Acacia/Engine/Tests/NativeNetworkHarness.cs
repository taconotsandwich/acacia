using System.Collections.Concurrent;
using Acacia.Engine.Networking;

namespace Acacia.Engine.Tests;

// The native world and every FFI operation stay on the owning engine thread.
// Managed clients can await sockets on the test thread while this world ticks.
internal sealed class NativeNetworkHarness : IDisposable
{
    private readonly BlockingCollection<Action<NetSession>> _commands = new(64);
    private readonly TaskCompletionSource _finished = new(TaskCreationOptions.RunContinuationsAsynchronously);
    private readonly Thread _thread;
    private NetSession? _session;

    internal NativeNetworkHarness()
    {
        _thread = new Thread(Run) { IsBackground = true, Name = "Acacia network test server" };
        _thread.Start();
        Invoke(_ => true);
    }

    private void Run()
    {
        try
        {
            using (NetSession session = NetSession.CreateStandalone())
            {
                _session = session;
                while (!_commands.IsCompleted)
                {
                    if (_commands.TryTake(out Action<NetSession>? command, 5))
                        command(session);
                    session.Tick();
                }
            }
            _finished.TrySetResult();
        }
        catch (Exception exception)
        {
            _finished.TrySetException(exception);
        }
    }

    internal T Invoke<T>(Func<NetSession, T> action)
    {
        if (Thread.CurrentThread == _thread)
            return action(_session!);
        var result = new TaskCompletionSource<T>(TaskCreationOptions.RunContinuationsAsynchronously);
        _commands.Add(session =>
        {
            try
            {
                result.SetResult(action(session));
            }
            catch (Exception exception)
            {
                result.SetException(exception);
            }
        });
        Task.WhenAny(result.Task, _finished.Task).WaitAsync(TimeSpan.FromSeconds(10)).GetAwaiter().GetResult();
        if (_finished.Task.IsCompleted)
        {
            _finished.Task.GetAwaiter().GetResult();
            throw new ObjectDisposedException(nameof(NativeNetworkHarness));
        }
        return result.Task.GetAwaiter().GetResult();
    }

    private void Invoke(Action<NetSession> action) =>
        Invoke(session =>
        {
            action(session);
            return true;
        });

    internal void StartServer(NetworkServerOptions options) => Invoke(session => session.StartServer(options));

    internal void StartClient(NetworkClientOptions options) => Invoke(session => session.StartClient(options));

    internal void Stop() => Invoke(session => session.Stop());

    internal void Tick() => Invoke(session => session.Tick());

    internal IReadOnlyCollection<ConnectionId> Connections => Invoke(session => session.Connections.ToArray());
    internal bool IsServer => Invoke(session => session.IsServer);
    internal bool IsClient => Invoke(session => session.IsClient);
    internal bool IsHost => Invoke(session => session.IsHost);
    internal ConnectionId LocalClientId => Invoke(session => session.LocalClientId);

    internal IDisposable OnMessage<T>(Action<ConnectionId, T> handler)
        where T : struct, INetMessage => Invoke(session => session.OnMessage(handler));

    internal void Send<T>(in T message, ConnectionId target, ChannelKind channel)
        where T : struct, INetMessage
    {
        T copy = message;
        Invoke(session => session.Send(in copy, target, channel));
    }

    internal void Send<T>(in T message, SendTarget target)
        where T : struct, INetMessage
    {
        T copy = message;
        Invoke(session => session.Send(in copy, target));
    }

    public void Dispose()
    {
        _commands.CompleteAdding();
        if (!_thread.Join(TimeSpan.FromSeconds(10)))
            throw new TimeoutException("Native test server did not stop.");
        _finished.Task.GetAwaiter().GetResult();
        _commands.Dispose();
    }
}
