#nullable enable

using System.Buffers.Binary;

namespace Acacia.Engine.Behavior;

internal static class BehaviorSnapshotParser
{
    private const ushort SnapshotVersion = 0;

    internal static BehaviorSnapshot Parse(ReadOnlySpan<byte> payload, ulong expectedRevision)
    {
        try
        {
            var reader = new SnapshotReader(payload);
            ReadHeader(ref reader, expectedRevision);
            string? currentState = reader.ReadNullableString("current state");
            string? previousState = reader.ReadNullableString("previous state");
            LayerStatus status = ReadStatus(reader.ReadByte("status"));

            int pathCount = reader.ReadCount("active path", sizeof(uint));
            var activePath = new string[pathCount];
            for (var index = 0; index < activePath.Length; index++)
            {
                activePath[index] = reader.ReadString($"active path {index}");
            }

            int nodeCount = reader.ReadCount("node status", sizeof(uint) + 2);
            var nodeStatuses = new BtNodeStatus[nodeCount];
            for (var index = 0; index < nodeStatuses.Length; index++)
            {
                string path = reader.ReadString($"node status {index} path");
                var kind = (BtNodeKind)reader.ReadByte($"node status {index} kind");
                LayerStatus nodeStatus = ReadStatus(
                    reader.ReadByte($"node status {index} status"));
                nodeStatuses[index] = new BtNodeStatus(path, kind, nodeStatus);
            }

            int delayCount = reader.ReadCount("active delay", (sizeof(uint) * 3) + 8);
            var activeDelays = new ActiveDelayTimer[delayCount];
            for (var index = 0; index < activeDelays.Length; index++)
            {
                string region = reader.ReadString($"active delay {index} region");
                string from = reader.ReadString($"active delay {index} source state");
                string to = reader.ReadString($"active delay {index} destination state");
                float elapsed = reader.ReadSingle($"active delay {index} elapsed");
                float delay = reader.ReadSingle($"active delay {index} duration");
                activeDelays[index] = new ActiveDelayTimer(region, from, to, elapsed, delay);
            }

            reader.RequireComplete();
            return new BehaviorSnapshot(
                currentState,
                previousState,
                status,
                activePath,
                nodeStatuses,
                activeDelays);
        }
        catch (InvalidOperationException)
        {
            throw;
        }
        catch (Exception exception) when (
            exception is ArgumentException or OverflowException)
        {
            throw new InvalidOperationException(
                "Native behavior snapshot payload is malformed.",
                exception);
        }
    }

    private static void ReadHeader(ref SnapshotReader reader, ulong expectedRevision)
    {
        ReadOnlySpan<byte> magic = reader.ReadBytes(4, "magic");
        if (magic[0] != (byte)'A' || magic[1] != (byte)'C' ||
            magic[2] != (byte)'B' || magic[3] != (byte)'S')
        {
            throw new InvalidOperationException(
                "Native behavior snapshot has an unexpected magic header.");
        }

        ushort version = reader.ReadUInt16("version");
        if (version != SnapshotVersion)
        {
            throw new InvalidOperationException(
                $"Native behavior snapshot: unsupported version {version}; expected {SnapshotVersion}.");
        }

        ushort reserved = reader.ReadUInt16("reserved header");
        if (reserved != 0)
        {
            throw new InvalidOperationException(
                "Native behavior snapshot has non-zero reserved header bytes.");
        }

        ulong revision = reader.ReadUInt64("graph revision");
        if (revision != expectedRevision)
        {
            throw new InvalidOperationException(
                $"Native behavior snapshot revision {revision} does not match active revision {expectedRevision}.");
        }
    }

    private static LayerStatus ReadStatus(byte value) => value switch
    {
        (byte)LayerStatus.Running => LayerStatus.Running,
        (byte)LayerStatus.Success => LayerStatus.Success,
        (byte)LayerStatus.Failure => LayerStatus.Failure,
        _ => throw new InvalidOperationException(
            $"Native behavior snapshot contains invalid layer status {value}."),
    };

    private ref struct SnapshotReader
    {
        private readonly ReadOnlySpan<byte> _payload;
        private int _offset;

        internal SnapshotReader(ReadOnlySpan<byte> payload)
        {
            _payload = payload;
            _offset = 0;
        }

        private int Remaining => _payload.Length - _offset;

        internal byte ReadByte(string field) => ReadBytes(1, field)[0];

        internal ushort ReadUInt16(string field) =>
            BinaryPrimitives.ReadUInt16LittleEndian(ReadBytes(sizeof(ushort), field));

        internal uint ReadUInt32(string field) =>
            BinaryPrimitives.ReadUInt32LittleEndian(ReadBytes(sizeof(uint), field));

        internal ulong ReadUInt64(string field) =>
            BinaryPrimitives.ReadUInt64LittleEndian(ReadBytes(sizeof(ulong), field));

        internal float ReadSingle(string field)
        {
            int bits = BinaryPrimitives.ReadInt32LittleEndian(ReadBytes(sizeof(float), field));
            return BitConverter.Int32BitsToSingle(bits);
        }

        internal int ReadCount(string field, int minimumBytesPerEntry)
        {
            uint count = ReadUInt32($"{field} count");
            if (count > int.MaxValue ||
                (minimumBytesPerEntry > 0 && count > (uint)(Remaining / minimumBytesPerEntry)))
            {
                throw new InvalidOperationException(
                    $"Native behavior snapshot {field} count {count} exceeds its payload.");
            }

            return (int)count;
        }

        internal string? ReadNullableString(string field)
        {
            byte present = ReadByte($"{field} presence");
            return present switch
            {
                0 => null,
                1 => ReadString(field),
                _ => throw new InvalidOperationException(
                    $"Native behavior snapshot {field} has invalid presence marker {present}."),
            };
        }

        internal string ReadString(string field)
        {
            uint length = ReadUInt32($"{field} length");
            if (length > int.MaxValue || length > (uint)Remaining)
            {
                throw new InvalidOperationException(
                    $"Native behavior snapshot {field} length {length} exceeds its payload.");
            }

            return RuntimeReferenceGuards.StrictUtf8.GetString(ReadBytes((int)length, field));
        }

        internal ReadOnlySpan<byte> ReadBytes(int length, string field)
        {
            if (length < 0 || length > Remaining)
            {
                throw new InvalidOperationException(
                    $"Native behavior snapshot ended while reading {field}.");
            }

            ReadOnlySpan<byte> value = _payload.Slice(_offset, length);
            _offset += length;
            return value;
        }

        internal void RequireComplete()
        {
            if (Remaining != 0)
            {
                throw new InvalidOperationException(
                    $"Native behavior snapshot contains {Remaining} trailing bytes.");
            }
        }
    }
}
