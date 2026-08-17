using System.Buffers.Binary;
using System.Collections.Generic;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Runtime.CompilerServices;
using System.Runtime.ExceptionServices;
using System.Runtime.InteropServices;
using System.Security.Cryptography;
using System.Text;
using System.Threading;
using RuntimeGCHandle = System.Runtime.InteropServices.GCHandle;

namespace Acacia.Engine.Networking;

internal static class ManagedNetWire
{
    private const uint ManagedNetWireV1Magic = 0x314E4341;
    private const byte ManagedNetWireV1 = 1;
    private const byte InternalControlFlag = 0x80;
    private const byte AssignClientIdControl = 1;
    private const byte AuthenticateControl = 2;
    internal const int HeaderSize = 20;

    public static byte[] Encode(ulong typeId, ChannelKind channel, ReadOnlySpan<byte> payload)
    {
        if (channel != ChannelKind.ReliableOrdered)
        {
            throw new NetException(
                "Managed WebSocket transport supports only ReliableOrdered channels.",
                NetError.Conflict);
        }
        if (payload.Length > NetworkPayloadLimits.MaxApplicationPayloadBytes)
            throw new NetException("WebSocket payload exceeds the application payload limit.", NetError.FrameTooLarge);
        byte[] frame = new byte[HeaderSize + payload.Length];
        BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(0, 4), ManagedNetWireV1Magic);
        frame[4] = ManagedNetWireV1;
        frame[5] = (byte)channel;
        BinaryPrimitives.WriteUInt64LittleEndian(frame.AsSpan(8, 8), typeId);
        BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(16, 4), payload.Length);
        payload.CopyTo(frame.AsSpan(HeaderSize));
        return frame;
    }

    public static byte[] EncodeClientIdentityAssignment(ulong authoritativeId)
    {
        if (authoritativeId == 0)
            throw new ArgumentOutOfRangeException(nameof(authoritativeId));
        byte[] frame = new byte[HeaderSize + sizeof(ulong)];
        BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(0, 4), ManagedNetWireV1Magic);
        frame[4] = ManagedNetWireV1;
        frame[5] = (byte)ChannelKind.ReliableOrdered;
        frame[6] = InternalControlFlag;
        frame[7] = AssignClientIdControl;
        BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(16, 4), sizeof(ulong));
        BinaryPrimitives.WriteUInt64LittleEndian(frame.AsSpan(HeaderSize, sizeof(ulong)), authoritativeId);
        return frame;
    }

    public static byte[] EncodeAuthentication(ReadOnlySpan<byte> ticket)
    {
        JoinTicketWire.ValidateTicketSize(ticket.Length, nameof(ticket));
        byte[] frame = new byte[HeaderSize + ticket.Length];
        BinaryPrimitives.WriteUInt32LittleEndian(frame.AsSpan(0, 4), ManagedNetWireV1Magic);
        frame[4] = ManagedNetWireV1;
        frame[5] = (byte)ChannelKind.ReliableOrdered;
        frame[6] = InternalControlFlag;
        frame[7] = AuthenticateControl;
        BinaryPrimitives.WriteInt32LittleEndian(frame.AsSpan(16, 4), ticket.Length);
        ticket.CopyTo(frame.AsSpan(HeaderSize));
        return frame;
    }

    public static bool TryDecodeAuthentication(ReadOnlySpan<byte> frame, out byte[] ticket)
    {
        ticket = Array.Empty<byte>();
        if (frame.Length < HeaderSize
            || frame.Length > HeaderSize + JoinTicketWire.MaxTicketBytes
            || BinaryPrimitives.ReadUInt32LittleEndian(frame[..4]) != ManagedNetWireV1Magic
            || frame[4] != ManagedNetWireV1
            || frame[5] != (byte)ChannelKind.ReliableOrdered
            || frame[6] != InternalControlFlag
            || frame[7] != AuthenticateControl
            || BinaryPrimitives.ReadUInt64LittleEndian(frame.Slice(8, 8)) != 0)
        {
            return false;
        }
        int length = BinaryPrimitives.ReadInt32LittleEndian(frame.Slice(16, 4));
        if (length != frame.Length - HeaderSize)
            return false;
        try
        {
            JoinTicketWire.ValidateTicketSize(length, nameof(frame));
        }
        catch (ArgumentException)
        {
            return false;
        }
        ticket = frame.Slice(HeaderSize, length).ToArray();
        return true;
    }

    public static bool HasReservedControlMetadata(ReadOnlySpan<byte> frame) =>
        frame.Length >= 8 && (frame[6] != 0 || frame[7] != 0);

    public static bool TryDecodeClientIdentityAssignment(
        ReadOnlySpan<byte> frame,
        out ulong authoritativeId)
    {
        authoritativeId = 0;
        if (frame.Length != HeaderSize + sizeof(ulong))
            return false;
        if (BinaryPrimitives.ReadUInt32LittleEndian(frame[..4]) != ManagedNetWireV1Magic
            || frame[4] != ManagedNetWireV1)
            return false;
        if (frame[5] != (byte)ChannelKind.ReliableOrdered
            || frame[6] != InternalControlFlag
            || frame[7] != AssignClientIdControl)
        {
            return false;
        }
        if (BinaryPrimitives.ReadUInt64LittleEndian(frame.Slice(8, 8)) != 0
            || BinaryPrimitives.ReadInt32LittleEndian(frame.Slice(16, 4)) != sizeof(ulong))
        {
            return false;
        }
        authoritativeId = BinaryPrimitives.ReadUInt64LittleEndian(
            frame.Slice(HeaderSize, sizeof(ulong)));
        return authoritativeId != 0;
    }

    public static bool TryDecode(
        ReadOnlySpan<byte> frame,
        out ulong typeId,
        out ChannelKind channel,
        out byte[] payload)
    {
        typeId = 0;
        channel = ChannelKind.ReliableOrdered;
        payload = Array.Empty<byte>();
        if (frame.Length < HeaderSize
            || frame.Length > HeaderSize + NetworkPayloadLimits.MaxApplicationPayloadBytes)
            return false;
        if (BinaryPrimitives.ReadUInt32LittleEndian(frame[..4]) != ManagedNetWireV1Magic)
            return false;
        if (frame[4] != ManagedNetWireV1)
            return false;
        if (frame[5] != (byte)ChannelKind.ReliableOrdered)
            return false;
        if (frame[6] != 0 || frame[7] != 0)
            return false;
        int payloadLen = BinaryPrimitives.ReadInt32LittleEndian(frame.Slice(16, 4));
        if (payloadLen < 0 || payloadLen != frame.Length - HeaderSize)
            return false;
        typeId = BinaryPrimitives.ReadUInt64LittleEndian(frame.Slice(8, 8));
        channel = (ChannelKind)frame[5];
        payload = frame.Slice(HeaderSize, payloadLen).ToArray();
        return true;
    }
}
