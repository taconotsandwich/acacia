using System.Buffers.Binary;

namespace Acacia.Engine.Networking;

internal static class ManagedNetWire
{
    private const byte InternalControlFlag = 0x80;
    private const byte AssignClientIdControl = 1;
    private const byte AuthenticateControl = 2;
    internal const int HeaderSize = 14;
    internal const int IdentityFrameSize = HeaderSize + 1 + sizeof(ulong);

    public static byte[] Encode(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        if (channel != ChannelKind.ReliableOrdered)
            throw new NetException(
                "WebSocket transport supports only ReliableOrdered channels.",
                new NetError.Conflict()
            );
        if (payload.Length > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            throw NetException.FrameTooLarge("WebSocket payload", payload.Length);
        byte[] frame = Header(0, typeId, payload.Length);
        payload.CopyTo(frame.AsSpan(HeaderSize));
        return frame;
    }

    public static byte[] EncodeClientIdentityAssignment(ulong authoritativeId)
    {
        if (authoritativeId == 0)
            throw new ArgumentOutOfRangeException(nameof(authoritativeId));
        byte[] frame = Header(InternalControlFlag, 0, 1 + sizeof(ulong));
        frame[HeaderSize] = AssignClientIdControl;
        BinaryPrimitives.WriteUInt64BigEndian(frame.AsSpan(HeaderSize + 1), authoritativeId);
        return frame;
    }

    public static byte[] EncodeAuthentication(ReadOnlySpan<byte> ticket)
    {
        JoinTicketWire.ValidateTicketSize(ticket.Length, nameof(ticket));
        byte[] frame = Header(InternalControlFlag, 0, 1 + ticket.Length);
        frame[HeaderSize] = AuthenticateControl;
        ticket.CopyTo(frame.AsSpan(HeaderSize + 1));
        return frame;
    }

    public static bool TryDecodeAuthentication(ReadOnlySpan<byte> frame, out byte[] ticket)
    {
        ticket = Array.Empty<byte>();
        if (
            !TryDecodeHeader(frame, InternalControlFlag, out ulong typeId, out ReadOnlySpan<byte> payload)
            || typeId != 0
            || payload.Length == 0
            || payload[0] != AuthenticateControl
        )
            return false;
        try
        {
            JoinTicketWire.ValidateTicketSize(payload.Length - 1, nameof(frame));
        }
        catch (ArgumentException)
        {
            return false;
        }
        ticket = payload[1..].ToArray();
        return true;
    }

    public static bool HasReservedControlMetadata(ReadOnlySpan<byte> frame) =>
        frame.Length > 0 && (frame[0] & InternalControlFlag) != 0;

    public static bool TryDecodeClientIdentityAssignment(ReadOnlySpan<byte> frame, out ulong authoritativeId)
    {
        authoritativeId = 0;
        if (
            !TryDecodeHeader(frame, InternalControlFlag, out ulong typeId, out ReadOnlySpan<byte> payload)
            || typeId != 0
            || payload.Length != 1 + sizeof(ulong)
            || payload[0] != AssignClientIdControl
        )
            return false;
        authoritativeId = BinaryPrimitives.ReadUInt64BigEndian(payload[1..]);
        return authoritativeId != 0;
    }

    public static bool TryDecode(
        ReadOnlySpan<byte> frame,
        out ulong typeId,
        out ChannelKind channel,
        out byte[] payload
    )
    {
        channel = ChannelKind.ReliableOrdered;
        payload = Array.Empty<byte>();
        if (!TryDecodeHeader(frame, 0, out typeId, out ReadOnlySpan<byte> body))
            return false;
        payload = body.ToArray();
        return true;
    }

    private static byte[] Header(byte flags, ulong typeId, int payloadLength)
    {
        byte[] frame = new byte[HeaderSize + payloadLength];
        frame[0] = flags;
        frame[1] = (byte)ChannelKind.ReliableOrdered;
        BinaryPrimitives.WriteUInt64BigEndian(frame.AsSpan(2, 8), typeId);
        BinaryPrimitives.WriteInt32BigEndian(frame.AsSpan(10, 4), payloadLength);
        return frame;
    }

    private static bool TryDecodeHeader(
        ReadOnlySpan<byte> frame,
        byte flags,
        out ulong typeId,
        out ReadOnlySpan<byte> payload
    )
    {
        typeId = 0;
        payload = default;
        if (
            frame.Length < HeaderSize
            || frame.Length > HeaderSize + NetworkPayloadLimits.MaxApplicationPayloadBytes
            || frame[0] != flags
            || frame[1] != (byte)ChannelKind.ReliableOrdered
            || BinaryPrimitives.ReadInt32BigEndian(frame.Slice(10, 4)) != frame.Length - HeaderSize
        )
            return false;
        typeId = BinaryPrimitives.ReadUInt64BigEndian(frame.Slice(2, 8));
        payload = frame[HeaderSize..];
        return true;
    }
}
