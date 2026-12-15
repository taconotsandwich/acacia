using System.Buffers;
using System.Text;

namespace Acacia.Engine;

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
            "top-level records"
        );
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
            "error detail"
        );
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
                $"{operation} returned a malformed non-OK response: {error.Message}"
            );
        }
        throw new ScriptPacketException(
            Header.Status,
            (Header.Flags & ScriptPacketFlags.Fatal) != 0,
            $"{operation} failed with {Header.Status}{detail}"
        );
    }

    public void Dispose()
    {
        byte[]? bytes = Interlocked.Exchange(ref _bytes, null);
        if (bytes is not null)
            ArrayPool<byte>.Shared.Return(bytes, clearArray: true);
    }

    private byte[] RequireBytes() => _bytes ?? throw new ObjectDisposedException(nameof(ScriptPacketResponse));
}
