using System.Buffers;

namespace Acacia.Engine;

internal sealed class ScriptPacketTransport
{
    private const int InitialResponseCapacity = 4_096;
    private static readonly AsyncLocal<ScriptPacketTransport?> TestOverride = new();
    private readonly IScriptPacketExchange _exchange;
    private long _crossingCount;

    internal ScriptPacketTransport(IScriptPacketExchange exchange, IScriptFixedBlobHost? fixedBlobs = null)
    {
        ArgumentNullException.ThrowIfNull(exchange);
        _exchange = exchange;
        FixedBlobs = fixedBlobs;
    }

    private static readonly ScriptPacketTransport NativeShared = new(
        NativeScriptPacketExchange.Instance,
#if ACACIA_BROWSER
        BrowserScriptFixedBlobHost.Instance
    );
#else
        NativeScriptFixedBlobHost.Instance
    );
#endif

    internal static ScriptPacketTransport Shared => TestOverride.Value ?? NativeShared;

    internal long CrossingCount => Interlocked.Read(ref _crossingCount);

    /// <summary>
    /// Where script owners on this transport keep their fixed-size fields. Null
    /// keeps them in packet-fetched managed copies.
    /// </summary>
    internal IScriptFixedBlobHost? FixedBlobs { get; }

    internal ScriptPacketResponse Send(ScriptPacketRequest request) => Send(request, InitialResponseCapacity);

    internal ScriptPacketResponse Send(ScriptPacketRequest request, int initialResponseCapacity)
    {
        ArgumentNullException.ThrowIfNull(request);
        if (
            initialResponseCapacity < ScriptPacketWire.HeaderSize
            || initialResponseCapacity > ScriptPacketWire.MaxPacketBytes
        )
        {
            throw new ArgumentOutOfRangeException(nameof(initialResponseCapacity));
        }
        int capacity = Math.Max(initialResponseCapacity, request.Bytes.Length);
        while (true)
        {
            if (capacity > ScriptPacketWire.MaxPacketBytes)
                throw new InvalidOperationException("Script packet response exceeds the ABI packet limit.");
            byte[] exchangeBuffer = ArrayPool<byte>.Shared.Rent(capacity);
            Span<byte> exchangeSpan = exchangeBuffer.AsSpan(0, capacity);
            exchangeSpan.Clear();
            request.Bytes.CopyTo(exchangeSpan);
            uint returnedStatus;
            try
            {
                Interlocked.Increment(ref _crossingCount);
                returnedStatus = _exchange.Exchange(exchangeSpan);
            }
            catch (Exception error)
            {
                ArrayPool<byte>.Shared.Return(exchangeBuffer, clearArray: true);
                if (error is ScriptPacketException)
                    throw;
                throw new ScriptPacketException(
                    ScriptPacketStatus.Internal,
                    fatal: true,
                    $"Script packet transport trapped: {error.Message}"
                );
            }

            ScriptPacketHeader header;
            try
            {
                header = ScriptPacketWire.ReadHeader(exchangeSpan);
            }
            catch (Exception error) when (error is InvalidDataException or OverflowException)
            {
                ArrayPool<byte>.Shared.Return(exchangeBuffer, clearArray: true);
                throw new ScriptPacketException(
                    ScriptPacketStatus.Internal,
                    fatal: true,
                    $"Script packet transport returned a malformed response: {error.Message}"
                );
            }
            if (returnedStatus != (uint)header.Status)
            {
                ArrayPool<byte>.Shared.Return(exchangeBuffer, clearArray: true);
                throw new ScriptPacketException(
                    ScriptPacketStatus.Internal,
                    fatal: true,
                    $"Script packet transport return {returnedStatus} disagrees with header status "
                        + $"{(uint)header.Status}."
                );
            }
            try
            {
                ValidateResponseIdentity(request.Header, header);
            }
            catch
            {
                ArrayPool<byte>.Shared.Return(exchangeBuffer, clearArray: true);
                throw;
            }
            if (header.Status == ScriptPacketStatus.BufferTooSmall)
            {
                if (header.RequiredBytes <= (uint)capacity || header.RequiredBytes > ScriptPacketWire.MaxPacketBytes)
                {
                    ArrayPool<byte>.Shared.Return(exchangeBuffer, clearArray: true);
                    throw new ScriptPacketException(
                        ScriptPacketStatus.Internal,
                        fatal: true,
                        $"BUFFER_TOO_SMALL required size {header.RequiredBytes} is not greater than sent capacity "
                            + $"{capacity} or exceeds the ABI limit."
                    );
                }
                capacity = checked((int)header.RequiredBytes);
                ArrayPool<byte>.Shared.Return(exchangeBuffer, clearArray: true);
                continue;
            }
            return new ScriptPacketResponse(exchangeBuffer, header);
        }
    }

    internal static IDisposable PushSharedForTests(ScriptPacketTransport transport)
    {
        ArgumentNullException.ThrowIfNull(transport);
        ScriptPacketTransport? previous = TestOverride.Value;
        TestOverride.Value = transport;
        return new TestTransportScope(previous);
    }

    private static void ValidateResponseIdentity(ScriptPacketHeader request, ScriptPacketHeader response)
    {
        if ((response.Flags & ScriptPacketFlags.Response) == 0)
            throw new ScriptPacketException(
                ScriptPacketStatus.Internal,
                fatal: true,
                "Script packet response flag is missing."
            );
        bool transactionMatches =
            request.Opcode == ScriptPacketOpcode.Prepare
                ? response.Status == ScriptPacketStatus.Ok
                    ? request.TransactionId == 0 && response.TransactionId != 0
                    : response.TransactionId == 0
                : response.TransactionId == request.TransactionId;
        if (response.Opcode != request.Opcode || response.RequestId != request.RequestId || !transactionMatches)
        {
            throw new ScriptPacketException(
                ScriptPacketStatus.Internal,
                fatal: true,
                "Script packet response identity does not match its request."
            );
        }
    }

    private sealed class TestTransportScope : IDisposable
    {
        private ScriptPacketTransport? _previous;

        internal TestTransportScope(ScriptPacketTransport? previous)
        {
            _previous = previous;
        }

        public void Dispose()
        {
            ScriptPacketTransport? previous = Interlocked.Exchange(ref _previous, null);
            TestOverride.Value = previous;
        }
    }
}
