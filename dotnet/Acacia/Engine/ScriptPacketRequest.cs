namespace Acacia.Engine;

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
