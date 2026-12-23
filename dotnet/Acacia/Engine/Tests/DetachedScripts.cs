using System.Reflection;
using System.Text;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Tests;

internal static class DetachedScripts
{
    private static long _nextEntityIndex = 1_000;
    private static long _nextAttachmentIdentity = 1_000;
    private static readonly FieldInfo AttachmentIdentity = typeof(AcaciaScript).GetField(
        "_attachmentIdentity",
        BindingFlags.Instance | BindingFlags.NonPublic
    ) ?? throw new InvalidOperationException("AcaciaScript attachment identity field is missing.");

    internal static T Create<T>(ulong entityBits = 0)
        where T : AcaciaScript, new()
    {
        ScriptThread.MarkCurrent();
        Type type = typeof(T);
        ulong typeId = System.IO.Hashing.XxHash64.HashToUInt64(Encoding.UTF8.GetBytes(type.FullName ?? type.Name));
        if (typeId == 0)
            typeId = 1;
        ScriptRuntime.RegisterManagedScriptFactory<T>(
            typeId,
            LayoutIdOf(type),
            type.FullName ?? type.Name,
            0,
            static () => new T()
        );

        var script = new T();
        ulong ownerEntityBits =
            entityBits != 0 ? entityBits : checked((ulong)Interlocked.Increment(ref _nextEntityIndex));
        script.Entity = new Entity(ownerEntityBits);
        AttachmentIdentity.SetValue(script, checked((ulong)Interlocked.Increment(ref _nextAttachmentIdentity)));
        var fields = FixedFieldsOf(type);
        ScriptOwnerKey owner = script.PacketOwnerKey;
        var transport = new ScriptPacketTransport(new DetachedScriptExchange(owner, fields));
        _ = ScriptOwnerCache.For(owner, transport);
        return script;
    }

    private static Dictionary<uint, (int Offset, int Width)> FixedFieldsOf(Type type)
    {
        var fields = new Dictionary<uint, (int Offset, int Width)>();
        for (Type? current = type; current is not null && current != typeof(AcaciaScript); current = current.BaseType)
        {
            AcaciaWovenFieldsAttribute? attribute = current.GetCustomAttribute<AcaciaWovenFieldsAttribute>(
                inherit: false
            );
            if (attribute is null)
                continue;
            foreach (string record in attribute.Fields.Split(';', StringSplitOptions.RemoveEmptyEntries))
            {
                string[] parts = record.Split(':');
                int offset = int.Parse(parts[2]);
                int width = int.Parse(parts[3]);
                if (width > 0)
                    fields[uint.Parse(parts[0])] = (offset, width);
            }
        }
        return fields;
    }

    private static ulong LayoutIdOf(Type type)
    {
        for (Type? current = type; current is not null && current != typeof(AcaciaScript); current = current.BaseType)
        {
            AcaciaWovenFieldsAttribute? attribute = current.GetCustomAttribute<AcaciaWovenFieldsAttribute>(
                inherit: false
            );
            if (attribute is not null)
                return attribute.LayoutId;
        }
        throw new InvalidOperationException($"Detached script '{type.FullName}' has no woven layout ID.");
    }

    private sealed class DetachedScriptExchange : IScriptPacketExchange
    {
        private readonly ScriptOwnerKey _owner;
        private readonly byte[] _fixedBytes;
        private readonly IReadOnlyDictionary<uint, (int Offset, int Width)> _fields;
        private static long _storageEpoch = 1_000_000_000;
        private ulong _ownerRevision = 1;
        private ulong _fixedRevision = 1;

        internal DetachedScriptExchange(ScriptOwnerKey owner, IReadOnlyDictionary<uint, (int Offset, int Width)> fields)
        {
            _owner = owner;
            _fields = fields;
            _fixedBytes = new byte[
                fields.Values.Select(field => checked(field.Offset + field.Width)).DefaultIfEmpty().Max()
            ];
        }

        public uint Exchange(Span<byte> packet)
        {
            ScriptPacketHeader request = ScriptPacketWire.ReadHeader(packet);
            return request.Opcode switch
            {
                ScriptPacketOpcode.Fetch => WriteFetch(packet, request),
                ScriptPacketOpcode.PatchNonReference => WritePatch(packet, request),
                _ => throw new InvalidOperationException($"Unexpected detached-script packet opcode {request.Opcode}."),
            };
        }

        private uint WriteFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(packet.Slice(ScriptPacketWire.HeaderSize));
            if (query.Owner != _owner || (query.Flags & ScriptFetchFlags.Fixed) == 0 || query.FieldCount != 0)
                throw new InvalidOperationException("Detached-script FETCH request was not a fixed-owner query.");

            const int payloadOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize;
            int fixedOffset = _fixedBytes.Length == 0 ? 0 : payloadOffset;
            int ownerNameOffset = ScriptPacketWire.Align8(payloadOffset + _fixedBytes.Length);
            ReadOnlySpan<byte> ownerName = "Detached"u8;
            int usedBytes = checked(ownerNameOffset + ownerName.Length);
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    _owner,
                    _ownerRevision,
                    _fixedRevision,
                    1,
                    checked((uint)fixedOffset),
                    checked((uint)_fixedBytes.Length),
                    0,
                    0,
                    0,
                    0,
                    checked((uint)ownerNameOffset),
                    checked((uint)ownerName.Length)
                )
            );
            _fixedBytes.CopyTo(packet[fixedOffset..]);
            ownerName.CopyTo(packet[ownerNameOffset..]);
            return WriteResponseHeader(
                packet,
                request,
                usedBytes,
                ScriptPacketWire.HeaderSize,
                payloadOffset,
                usedBytes - payloadOffset
            );
        }

        private uint WritePatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord patchOwner = ScriptPacketWire.ReadPatchOwner(
                packet.Slice(ScriptPacketWire.HeaderSize)
            );
            if (patchOwner.Owner != _owner || patchOwner.ExpectedOwnerRevision != _ownerRevision)
                throw new InvalidOperationException("Detached-script PATCH owner identity or revision mismatched.");

            _ownerRevision++;
            _fixedRevision++;
            Interlocked.Increment(ref _storageEpoch);
            int resultsOffset = ScriptPacketWire.Align8(
                ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize
            );
            int usedBytes = checked(
                resultsOffset + checked((int)patchOwner.PatchCount) * ScriptPacketWire.PatchResultSize
            );
            ScriptMutationPatchRecord[] patches = new ScriptMutationPatchRecord[patchOwner.PatchCount];
            for (int index = 0; index < patches.Length; index++)
            {
                patches[index] = ScriptPacketWire.ReadMutationPatch(
                    packet.Slice(checked((int)patchOwner.PatchesOffset) + index * ScriptPacketWire.MutationPatchSize)
                );
                var patch = patches[index];
                var field = _fields[patch.FieldId];
                if (patch.ValueLength != field.Width)
                    throw new InvalidOperationException("Detached-script PATCH value has the wrong fixed-field width.");
                packet
                    .Slice(checked((int)patch.ValueOffset), field.Width)
                    .CopyTo(_fixedBytes.AsSpan(field.Offset, field.Width));
            }

            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(
                    _owner,
                    _ownerRevision,
                    _fixedRevision,
                    1,
                    checked((uint)resultsOffset),
                    patchOwner.PatchCount
                )
            );
            for (int index = 0; index < patches.Length; index++)
            {
                ScriptPacketWire.WritePatchResult(
                    packet.Slice(resultsOffset + index * ScriptPacketWire.PatchResultSize),
                    new ScriptPatchResultRecord(patches[index].FieldId, _fixedRevision)
                );
            }
            return WriteResponseHeader(
                packet,
                request,
                usedBytes,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                usedBytes - resultsOffset
            );
        }

        private uint WriteResponseHeader(
            Span<byte> packet,
            ScriptPacketHeader request,
            int usedBytes,
            int recordsOffset,
            int payloadOffset,
            int payloadLength
        )
        {
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    request.Opcode,
                    ScriptPacketFlags.Response,
                    ScriptPacketStatus.Ok,
                    checked((uint)usedBytes),
                    checked((uint)usedBytes),
                    1,
                    checked((uint)recordsOffset),
                    checked((uint)payloadOffset),
                    checked((uint)payloadLength),
                    request.RequestId,
                    0,
                    unchecked((ulong)Interlocked.Read(ref _storageEpoch))
                )
            );
            return (uint)ScriptPacketStatus.Ok;
        }
    }
}
