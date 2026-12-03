using System.Text;
using System.Buffers;

namespace Acacia.Engine;

internal interface IScriptPacketExchange
{
    uint Exchange(Span<byte> packet);
}

internal sealed class NativeScriptPacketExchange : IScriptPacketExchange
{
    internal static NativeScriptPacketExchange Instance { get; } = new();

    private NativeScriptPacketExchange()
    {
    }

    public unsafe uint Exchange(Span<byte> packet)
    {
        fixed (byte* packetPointer = packet)
        {
            return NativeMethods.acacia_script_exchange(
                (IntPtr)packetPointer,
                checked((uint)packet.Length));
        }
    }
}

internal sealed class ScriptPacketRequest
{
    internal ScriptPacketRequest(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        Header = ScriptPacketWire.ReadHeader(bytes);
        if ((Header.Flags & ScriptPacketFlags.Response) != 0 || Header.Status != ScriptPacketStatus.Ok)
            throw new ArgumentException("A script packet request cannot carry response state.", nameof(bytes));
        if (Header.RequestId == 0)
            throw new ArgumentException("A script packet request requires a nonzero request ID.", nameof(bytes));
        if (Header.UsedBytes != bytes.Length)
            throw new ArgumentException("A script packet request must own exactly its used bytes.", nameof(bytes));
        Bytes = bytes;
    }

    internal byte[] Bytes { get; }

    internal ScriptPacketHeader Header { get; }
}

internal sealed class ScriptPacketResponse : IDisposable
{
    private byte[]? _bytes;

    internal ScriptPacketResponse(byte[] bytes, ScriptPacketHeader header)
    {
        _bytes = bytes;
        Header = header;
    }

    internal ScriptPacketHeader Header { get; }

    internal ReadOnlySpan<byte> UsedBytes => RequireBytes().AsSpan(0, checked((int)Header.UsedBytes));

    internal ReadOnlySpan<byte> TopRecords(int recordSize)
    {
        ReadOnlySpan<byte> packet = UsedBytes;
        ReadOnlySpan<byte> records = ScriptPacketWire.SliceRecords(
            packet,
            Header.RecordsOffset,
            Header.RecordCount,
            recordSize,
            "top-level records");
        if (!records.IsEmpty && Header.RecordsOffset != ScriptPacketWire.HeaderSize)
            throw new InvalidDataException("Top-level script packet records do not begin after the header.");
        return records;
    }

    internal string? ErrorDetail()
    {
        if (Header.Status == ScriptPacketStatus.Ok || Header.Status == ScriptPacketStatus.BufferTooSmall)
            return null;
        if (Header.RecordCount != 0 || Header.RecordsOffset != 0)
            throw new InvalidDataException("A failed script packet response contains top-level records.");
        if (Header.PayloadLength == 0)
            throw new InvalidDataException("A failed script packet response is missing error detail.");
        if (Header.PayloadLength > ScriptPacketWire.MaxUtf8Bytes)
            throw new InvalidDataException("Script packet error detail exceeds the ABI limit.");
        ReadOnlySpan<byte> detail = ScriptPacketWire.Slice(
            UsedBytes,
            Header.PayloadOffset,
            Header.PayloadLength,
            8,
            "error detail");
        try
        {
            return RuntimeReferenceGuards.StrictUtf8.GetString(detail);
        }
        catch (DecoderFallbackException error)
        {
            throw new InvalidDataException("Script packet error detail is not strict UTF-8.", error);
        }
    }

    internal void ThrowIfFailed(string operation)
    {
        if (Header.Status == ScriptPacketStatus.Ok)
            return;
        string detail;
        try
        {
            detail = ErrorDetail() is { Length: > 0 } text ? $": {text}" : string.Empty;
        }
        catch (Exception error) when (error is InvalidDataException or OverflowException)
        {
            throw new ScriptPacketException(
                ScriptPacketStatus.Internal,
                fatal: true,
                $"{operation} returned a malformed non-OK response: {error.Message}");
        }
        throw new ScriptPacketException(
            Header.Status,
            (Header.Flags & ScriptPacketFlags.Fatal) != 0,
            $"{operation} failed with {Header.Status}{detail}");
    }

    public void Dispose()
    {
        byte[]? bytes = Interlocked.Exchange(ref _bytes, null);
        if (bytes is not null)
            ArrayPool<byte>.Shared.Return(bytes, clearArray: true);
    }

    private byte[] RequireBytes()
        => _bytes ?? throw new ObjectDisposedException(nameof(ScriptPacketResponse));
}

internal sealed class ScriptPacketException : InvalidOperationException
{
    internal ScriptPacketException(ScriptPacketStatus status, bool fatal, string message)
        : base(message)
    {
        Status = status;
        Fatal = fatal;
    }

    internal ScriptPacketStatus Status { get; }

    internal bool Fatal { get; }
}

internal sealed class ScriptPacketTransport
{
    private const int InitialResponseCapacity = 4_096;
    private static readonly AsyncLocal<ScriptPacketTransport?> TestOverride = new();
    private readonly IScriptPacketExchange _exchange;
    private long _crossingCount;

    internal ScriptPacketTransport(
        IScriptPacketExchange exchange,
        IScriptFixedBlobHost? fixedBlobs = null)
    {
        ArgumentNullException.ThrowIfNull(exchange);
        _exchange = exchange;
        FixedBlobs = fixedBlobs;
    }

    private static readonly ScriptPacketTransport NativeShared =
        new(
            NativeScriptPacketExchange.Instance,
#if ACACIA_BROWSER
            BrowserScriptFixedBlobHost.Instance);
#else
            NativeScriptFixedBlobHost.Instance);
#endif

    internal static ScriptPacketTransport Shared => TestOverride.Value ?? NativeShared;

    internal long CrossingCount => Interlocked.Read(ref _crossingCount);

    /// <summary>
    /// Where script owners on this transport keep their fixed-size fields. Null
    /// keeps them in packet-fetched managed copies.
    /// </summary>
    internal IScriptFixedBlobHost? FixedBlobs { get; }

    internal ScriptPacketResponse Send(ScriptPacketRequest request)
        => Send(request, InitialResponseCapacity);

    internal ScriptPacketResponse Send(
        ScriptPacketRequest request,
        int initialResponseCapacity)
    {
        ArgumentNullException.ThrowIfNull(request);
        if (initialResponseCapacity < ScriptPacketWire.HeaderSize ||
            initialResponseCapacity > ScriptPacketWire.MaxPacketBytes)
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
                    $"Script packet transport trapped: {error.Message}");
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
                    $"Script packet transport returned a malformed response: {error.Message}");
            }
            if (returnedStatus != (uint)header.Status)
            {
                ArrayPool<byte>.Shared.Return(exchangeBuffer, clearArray: true);
                throw new ScriptPacketException(
                    ScriptPacketStatus.Internal,
                    fatal: true,
                    $"Script packet transport return {returnedStatus} disagrees with header status {(uint)header.Status}.");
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
                if (header.RequiredBytes <= (uint)capacity ||
                    header.RequiredBytes > ScriptPacketWire.MaxPacketBytes)
                {
                    ArrayPool<byte>.Shared.Return(exchangeBuffer, clearArray: true);
                    throw new ScriptPacketException(
                        ScriptPacketStatus.Internal,
                        fatal: true,
                        $"BUFFER_TOO_SMALL required size {header.RequiredBytes} is not greater than sent capacity {capacity} or exceeds the ABI limit.");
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

    private static void ValidateResponseIdentity(
        ScriptPacketHeader request,
        ScriptPacketHeader response)
    {
        if ((response.Flags & ScriptPacketFlags.Response) == 0)
            throw new ScriptPacketException(
                ScriptPacketStatus.Internal,
                fatal: true,
                "Script packet response flag is missing.");
        bool transactionMatches = request.Opcode == ScriptPacketOpcode.Prepare
            ? response.Status == ScriptPacketStatus.Ok
                ? request.TransactionId == 0 && response.TransactionId != 0
                : response.TransactionId == 0
            : response.TransactionId == request.TransactionId;
        if (response.Opcode != request.Opcode ||
            response.RequestId != request.RequestId ||
            !transactionMatches)
        {
            throw new ScriptPacketException(
                ScriptPacketStatus.Internal,
                fatal: true,
                "Script packet response identity does not match its request.");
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

internal readonly record struct ScriptFieldPatch(
    uint FieldId,
    ulong ExpectedFieldRevision,
    ScriptMutationPatchFlags Flags,
    ReadOnlyMemory<byte> Value);

internal sealed record ScriptAdoptionFieldData(
    uint FieldId,
    uint Flags,
    ReadOnlyMemory<byte> Data);

internal sealed record ScriptAdoptionNodeData(
    uint LocalId,
    ulong ConcreteTypeId,
    ulong ExpectedLayoutId,
    ReadOnlyMemory<byte> FixedBytes,
    IReadOnlyList<ScriptAdoptionFieldData> DynamicFields,
    IAcaciaReferenceObject Reference);
