#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Buffers;
using System.Buffers.Binary;
using System.Collections.Concurrent;
using System.Collections.ObjectModel;
using System.ComponentModel;
using System.Net;
using System.Net.Sockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Text;

namespace Acacia.Engine.Http;

internal sealed class NativeHttpRequestCancellations
{
    private readonly ConcurrentDictionary<RequestKey, Entry> _entries = new();
    private readonly object _sync = new();
    private bool _abandoned;

    internal Lease Register(
        ulong generation,
        ulong requestId,
        CancellationToken lifetime)
    {
        var key = new RequestKey(generation, requestId);
        var entry = new Entry(lifetime);
        lock (_sync)
        {
            if (_abandoned)
            {
                entry.Dispose();
                throw new ObjectDisposedException(nameof(NativeHttpRequestCancellations));
            }
            if (!_entries.TryAdd(key, entry))
            {
                entry.Dispose();
                throw new InvalidOperationException("Native HTTP request cancellation key was reused.");
            }
        }
        return new Lease(this, key, entry);
    }

    internal bool Cancel(ulong generation, ulong requestId)
    {
        lock (_sync)
        {
            if (!_entries.TryGetValue(new RequestKey(generation, requestId), out Entry? entry))
                return false;
            entry.Abort();
            return true;
        }
    }

    internal bool AbandonAll()
    {
        lock (_sync)
        {
            Entry[] entries = _entries.Values.ToArray();
            if (entries.Any(static entry => !entry.CanAbandon))
                return false;

            _abandoned = true;
            _entries.Clear();
            foreach (Entry entry in entries)
                entry.Abandon();
            return true;
        }
    }

    internal int Count
    {
        get
        {
            lock (_sync)
                return _entries.Count;
        }
    }

    private void Release(RequestKey key, Entry entry)
    {
        lock (_sync)
        {
            if (_entries.TryRemove(key, out Entry? removed))
            {
                if (!ReferenceEquals(removed, entry))
                {
                    throw new InvalidOperationException(
                        "Native HTTP request cancellation lease changed ownership.");
                }
                entry.Dispose();
            }
        }
    }

    internal readonly record struct RequestKey(ulong Generation, ulong RequestId);

    internal sealed class Lease : IDisposable
    {
        private readonly NativeHttpRequestCancellations _owner;
        private readonly RequestKey _key;
        private Entry? _entry;

        internal Lease(
            NativeHttpRequestCancellations owner,
            RequestKey key,
            Entry entry)
        {
            _owner = owner;
            _key = key;
            _entry = entry;
        }

        internal CancellationToken Token => Volatile.Read(ref _entry)?.Token
            ?? throw new ObjectDisposedException(nameof(Lease));

        internal bool TryBeginCompletion()
        {
            Entry entry = Volatile.Read(ref _entry)
                ?? throw new ObjectDisposedException(nameof(Lease));
            return entry.TryBeginCompletion();
        }

        public void Dispose()
        {
            Entry? entry = Interlocked.Exchange(ref _entry, null);
            if (entry is not null)
                _owner.Release(_key, entry);
        }
    }

    internal sealed class Entry : IDisposable
    {
        private const int Active = 0;
        private const int Aborted = 1;
        private const int Completing = 2;

        private readonly object _sync = new();
        private CancellationTokenSource? _source;
        private Task? _cancellation;
        private int _outcome;

        internal Entry(CancellationToken lifetime)
        {
            _source = CancellationTokenSource.CreateLinkedTokenSource(lifetime);
        }

        internal CancellationToken Token
        {
            get
            {
                lock (_sync)
                {
                    return _source?.Token
                        ?? throw new ObjectDisposedException(nameof(Entry));
                }
            }
        }

        internal bool TryBeginCompletion() =>
            Interlocked.CompareExchange(ref _outcome, Completing, Active) == Active;

        internal bool CanAbandon
        {
            get
            {
                lock (_sync)
                    return _cancellation is null || _cancellation.IsCompleted;
            }
        }

        internal void Abandon()
        {
            CancellationTokenSource? source;
            lock (_sync)
            {
                Interlocked.Exchange(ref _outcome, Aborted);
                source = _source;
                _source = null;
                _cancellation = null;
            }
            source?.Dispose();
        }

        internal void Abort()
        {
            if (Interlocked.CompareExchange(ref _outcome, Aborted, Active) != Active)
                return;

            Task? cancellation = null;
            lock (_sync)
            {
                if (_source is not null)
                {
                    cancellation = _source.CancelAsync();
                    _cancellation = cancellation;
                }
            }

            if (cancellation is not null && !cancellation.IsCompletedSuccessfully)
                _ = ObserveCancellationAsync(cancellation);
        }

        public void Dispose()
        {
            CancellationTokenSource? source;
            Task? cancellation;
            lock (_sync)
            {
                source = _source;
                _source = null;
                cancellation = _cancellation;
            }

            if (source is null)
                return;
            if (cancellation is null || cancellation.IsCompleted)
            {
                source.Dispose();
                return;
            }
            _ = DisposeAfterCancellationAsync(source, cancellation);
        }

        private static async Task ObserveCancellationAsync(Task cancellation)
        {
            try { await cancellation.ConfigureAwait(false); }
            catch { }
        }

        private static async Task DisposeAfterCancellationAsync(
            CancellationTokenSource source,
            Task cancellation)
        {
            try { await cancellation.ConfigureAwait(false); }
            catch { }
            source.Dispose();
        }
    }
}
#endif
