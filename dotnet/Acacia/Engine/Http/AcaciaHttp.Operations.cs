#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_HTTP
using System.Net.Http.Headers;
using System.Runtime.Loader;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_NETWORKING
using Acacia.Engine.Networking;
#endif

namespace Acacia.Engine.Http;

public static partial class AcaciaHttp
{
    private static void RetireStaleOutboundCompletion<T>(Task<T> completed)
    {
        try
        {
            if (completed.IsFaulted)
                _ = completed.Exception;
            else if (completed.Status == TaskStatus.RanToCompletion && completed.Result is IDisposable disposable)
            {
                disposable.Dispose();
            }
        }
        catch (Exception exception)
        {
            try
            {
                Console.Error.WriteLine($"[Acacia.Http] Failed to retire a stale outbound result: {exception}");
            }
            catch { }
        }
    }

    private static void ReleaseTrackedOperation(Task completed, object? state)
    {
        _ = completed;
        ((OutboundOperation)state!).Dispose();
    }

    private static async ValueTask<byte[]> ReadBoundedAsync(
        HttpContent content,
        int maximumBytes,
        AcaciaHttpError error,
        string direction,
        CancellationToken cancellationToken
    )
    {
        long? contentLength = content.Headers.ContentLength;
        if (contentLength > maximumBytes)
        {
            throw new AcaciaHttpException(
                error,
                $"HTTP {direction} body exceeds the configured {maximumBytes}-byte limit."
            );
        }

        int initialCapacity = contentLength is > 0 and <= int.MaxValue
            ? (int)contentLength.Value
            : Math.Min(16 * 1024, maximumBytes);
        using var payload = new BoundedHttpBuffer(maximumBytes, initialCapacity, error, direction);
        await content.CopyToAsync(payload, cancellationToken).ConfigureAwait(false);
        return payload.ToArray();
    }

    private static ByteArrayContent CreateBufferedContent(byte[] payload, HttpContentHeaders sourceHeaders)
    {
        var content = new ByteArrayContent(payload);
        foreach ((string name, IEnumerable<string> values) in sourceHeaders)
        {
            if (string.Equals(name, "Content-Length", StringComparison.OrdinalIgnoreCase))
                continue;
            if (!content.Headers.TryAddWithoutValidation(name, values))
            {
                content.Dispose();
                throw new InvalidOperationException($"Unable to preserve HTTP content header '{name}'.");
            }
        }
        return content;
    }

    private static void ConfigureForCurrentScope(HttpClient? client, AcaciaHttpOptions? options)
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        HttpTypeRegistry.WithActiveGameplayOwner(gameplayOwner =>
        {
            lock (ConfigurationGate)
            {
                HttpClientState baseline = gameplayOwner is not null ? Volatile.Read(ref _state) : _hostState;
                var replacement = new HttpClientState(
                    client ?? baseline.Client,
                    options ?? baseline.Options,
                    gameplayOwner is not null ? new WeakReference<AssemblyLoadContext>(gameplayOwner) : null
                );
                if (gameplayOwner is null)
                    _hostState = replacement;
                Volatile.Write(ref _state, replacement);
            }
        });
    }

    private static OutboundOperation BeginOutboundOperation()
    {
        using IDisposable admission = ManagedServiceStartGate.Enter();
        lock (PlayOperationGate)
        {
            if (_playClosing)
            {
                throw new InvalidOperationException(
                    "Outbound HTTP operations are unavailable during managed play shutdown."
                );
            }
            checked
            {
                _activeOperations++;
            }
            CancellationToken generationToken = _playGenerationActive
                ? _playLifetime?.Token ?? CancellationToken.None
                : CancellationToken.None;
            return new OutboundOperation(generationToken, _operationEpoch);
        }
    }

    private static void CompleteOutboundOperation(long operationEpoch)
    {
        lock (PlayOperationGate)
        {
            if (operationEpoch != _operationEpoch)
                return;
            _activeOperations--;
            if (_activeOperations == 0)
                Monitor.PulseAll(PlayOperationGate);
        }
    }

    private sealed class OutboundOperation : IDisposable
    {
        private readonly long _operationEpoch;
        private int _completed;

        internal OutboundOperation(CancellationToken generationToken, long operationEpoch)
        {
            GenerationToken = generationToken;
            _operationEpoch = operationEpoch;
        }

        internal CancellationToken GenerationToken { get; }

        internal OutboundPublicationLease? TryBeginPublication()
        {
            lock (PlayOperationGate)
            {
                if (_operationEpoch != AcaciaHttp._operationEpoch)
                    return null;
                checked
                {
                    _activePublications++;
                }
                return new OutboundPublicationLease(_operationEpoch);
            }
        }

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _completed, 1) == 0)
                CompleteOutboundOperation(_operationEpoch);
        }
    }

    private sealed record OutboundPublication<T>(TaskCompletionSource<T> Completion, OutboundOperation Operation);

    private sealed class OutboundPublicationLease : IDisposable
    {
        private readonly long _operationEpoch;
        private int _released;

        internal OutboundPublicationLease(long operationEpoch)
        {
            _operationEpoch = operationEpoch;
        }

        internal bool IsCurrentEpoch => _operationEpoch == AcaciaHttp._operationEpoch;

        public void Dispose()
        {
            if (Interlocked.Exchange(ref _released, 1) != 0)
                return;
            lock (PlayOperationGate)
            {
                if (_operationEpoch != AcaciaHttp._operationEpoch)
                    return;
                _activePublications--;
                if (_activePublications == 0)
                    Monitor.PulseAll(PlayOperationGate);
            }
        }
    }

    private sealed class BoundedHttpBuffer : Stream
    {
        private readonly int _maximumBytes;
        private readonly AcaciaHttpError _error;
        private readonly string _direction;
        private readonly MemoryStream _buffer;

        internal BoundedHttpBuffer(int maximumBytes, int initialCapacity, AcaciaHttpError error, string direction)
        {
            _maximumBytes = maximumBytes;
            _error = error;
            _direction = direction;
            _buffer = new MemoryStream(initialCapacity);
        }

        public override bool CanRead => false;
        public override bool CanSeek => false;
        public override bool CanWrite => true;
        public override long Length => _buffer.Length;

        public override long Position
        {
            get => _buffer.Position;
            set => throw new NotSupportedException();
        }

        public override void Flush() { }

        public override Task FlushAsync(CancellationToken cancellationToken)
        {
            cancellationToken.ThrowIfCancellationRequested();
            return Task.CompletedTask;
        }

        public override int Read(byte[] buffer, int offset, int count)
        {
            _ = buffer;
            _ = offset;
            _ = count;
            throw new NotSupportedException();
        }

        public override long Seek(long offset, SeekOrigin origin)
        {
            _ = offset;
            _ = origin;
            throw new NotSupportedException();
        }

        public override void SetLength(long value)
        {
            _ = value;
            throw new NotSupportedException();
        }

        public override void Write(byte[] buffer, int offset, int count)
        {
            EnsureWithinLimit(count);
            _buffer.Write(buffer, offset, count);
        }

        public override void Write(ReadOnlySpan<byte> buffer)
        {
            EnsureWithinLimit(buffer.Length);
            _buffer.Write(buffer);
        }

        public override ValueTask WriteAsync(ReadOnlyMemory<byte> buffer, CancellationToken cancellationToken = default)
        {
            cancellationToken.ThrowIfCancellationRequested();
            EnsureWithinLimit(buffer.Length);
            _buffer.Write(buffer.Span);
            return ValueTask.CompletedTask;
        }

        public override Task WriteAsync(byte[] buffer, int offset, int count, CancellationToken cancellationToken)
        {
            cancellationToken.ThrowIfCancellationRequested();
            Write(buffer, offset, count);
            return Task.CompletedTask;
        }

        public override void WriteByte(byte value)
        {
            EnsureWithinLimit(1);
            _buffer.WriteByte(value);
        }

        internal byte[] ToArray() => _buffer.ToArray();

        protected override void Dispose(bool disposing)
        {
            if (disposing)
                _buffer.Dispose();
            base.Dispose(disposing);
        }

        private void EnsureWithinLimit(int count)
        {
            if (_buffer.Length + count > _maximumBytes)
            {
                throw new AcaciaHttpException(
                    _error,
                    $"HTTP {_direction} body exceeds the configured {_maximumBytes}-byte limit."
                );
            }
        }
    }

    private sealed record HttpClientState(
        HttpClient Client,
        AcaciaHttpOptions Options,
        WeakReference<AssemblyLoadContext>? GameplayOwner
    );
}
#endif
