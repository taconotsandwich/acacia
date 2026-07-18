using System.Buffers.Binary;
using Acacia.Engine;
using Xunit;

namespace Acacia.Engine.Tests;
public sealed partial class ScriptImplicitWriteBatchTests {

    private sealed class ImplicitBatchExchange : IScriptPacketExchange
    {
        internal static readonly ScriptOwnerKey Owner =
            ScriptOwnerKey.ForScript(0xc01, 0xc02, 0xc03, 0xc04);
        internal static readonly ScriptOwnerKey SecondOwner =
            ScriptOwnerKey.ForScript(0xd01, 0xd02, 0xd03, 0xd04);

        private readonly Dictionary<uint, FieldState> _fields = new()
        {
            [FieldA] = new FieldState(
                [0x10],
                10,
                ScriptDynamicEncoding.Opaque,
                ScriptDynamicFieldFlags.None),
            [FieldB] = new FieldState(
                [0x20],
                20,
                ScriptDynamicEncoding.Opaque,
                ScriptDynamicFieldFlags.None),
            [FieldC] = new FieldState(
                [0, 0, 0, 0],
                30,
                ScriptDynamicEncoding.Scalar,
                ScriptDynamicFieldFlags.None),
        };
        private readonly byte[] _fixedBytes = [0x10, 0, 0, 0, 0, 0, 0, 0];
        private ulong _ownerRevision = 30;
        private ulong _fixedRevision = 31;
        private readonly byte[] _secondFixedBytes = new byte[sizeof(ulong)];
        private ulong _secondOwnerRevision = 50;
        private ulong _secondFixedRevision = 51;
        private ulong _storageEpoch = 40;

        internal bool RejectNextPatch { get; set; }

        internal bool ResetCachesOnNextPatch { get; set; }

        internal bool MutateSecondOwnerOnResetPatch { get; set; }

        internal bool MutateOwnerOnResetFetch { get; set; }

        internal bool ResetCachesOnNextFetch { get; set; }

        internal bool ReturnResolvedReference { get; set; }

        internal ulong InstallExpectedGraphRevision { get; private set; }

        internal int InstallCount { get; private set; }

        internal int SecondOwnerFixedFetchCount { get; private set; }

        internal int SecondOwnerPatchCount { get; private set; }

        internal ulong SecondOwnerRequestedFieldRevision { get; private set; }

        internal ulong SecondOwnerRequestedOwnerRevision { get; private set; }

        internal int PatchCount { get; private set; }

        internal List<uint[]> PatchedFieldIds { get; } = new();

        internal List<string> Operations { get; } = new();

        public uint Exchange(Span<byte> packet)
        {
            ScriptPacketHeader request = ScriptPacketWire.ReadHeader(packet);
            return request.Opcode switch
            {
                ScriptPacketOpcode.Fetch => WriteFetch(packet, request),
                ScriptPacketOpcode.PatchNonReference => WritePatch(packet, request),
                ScriptPacketOpcode.InstallHandles => WriteInstallRejected(packet, request),
                _ => throw new InvalidOperationException($"Unexpected opcode {request.Opcode}."),
            };
        }

        private uint WriteFetch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptFetchQuery query = ScriptPacketWire.ReadFetchQuery(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (query.Owner != Owner && query.Owner != SecondOwner)
                throw new InvalidOperationException("Unexpected implicit-batch FETCH request.");
            if (query.FieldCount == 0)
            {
                if (query.Owner == SecondOwner)
                    return WriteFixedFetch(packet, request, query.Owner);
                bool metadataOnlyFixed =
                    (query.Flags & ScriptFetchFlags.MetadataOnly) != 0;
                bool resolveFixed =
                    (query.Flags & ScriptFetchFlags.ResolveReferences) != 0;
                return metadataOnlyFixed || resolveFixed
                    ? WriteFixedFetch(packet, request, query)
                    : WriteFixedFetch(packet, request, query.Owner);
            }
            if (query.Owner != Owner)
                throw new InvalidOperationException("Unexpected second-owner dynamic FETCH request.");
            if ((query.Flags & ScriptFetchFlags.Fixed) != 0)
                throw new InvalidOperationException("Dynamic FETCH unexpectedly requested fixed bytes.");
            bool metadataOnly = (query.Flags & ScriptFetchFlags.MetadataOnly) != 0;
            var fieldIds = new uint[query.FieldCount];
            for (int index = 0; index < fieldIds.Length; index++)
            {
                fieldIds[index] = BinaryPrimitives.ReadUInt32LittleEndian(
                    packet.Slice(checked((int)query.FieldIdsOffset) + index * sizeof(uint)));
            }
            Operations.Add(
                metadataOnly
                    ? $"FETCH-METADATA:{string.Join(',', fieldIds)}"
                    : $"FETCH:{string.Join(',', fieldIds)}");
            if (ResetCachesOnNextFetch && MutateOwnerOnResetFetch)
            {
                MutateOwnerOnResetFetch = false;
                FieldState field = _fields[FieldB];
                _fields[FieldB] = new FieldState(
                    [0x22],
                    field.Revision + 1,
                    field.Encoding,
                    field.Flags);
                _ownerRevision++;
                _storageEpoch++;
            }

            bool includeReference = ReturnResolvedReference &&
                (query.Flags & ScriptFetchFlags.ResolveReferences) != 0 &&
                fieldIds.Contains(FieldA);
            int dynamicOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize;
            int metadataEnd = dynamicOffset +
                fieldIds.Length * ScriptPacketWire.DynamicFieldSize;
            int referencesOffset = includeReference
                ? ScriptPacketWire.Align8(metadataEnd)
                : 0;
            if (includeReference)
                metadataEnd = referencesOffset + ScriptPacketWire.ResolvedReferenceSize;
            int dataCursor = ScriptPacketWire.Align8(
                metadataEnd);
            var dataOffsets = new int[fieldIds.Length];
            if (!metadataOnly)
            {
                for (int index = 0; index < fieldIds.Length; index++)
                {
                    dataOffsets[index] = dataCursor;
                    dataCursor = ScriptPacketWire.Align8(
                        dataCursor + _fields[fieldIds[index]].Bytes.Length);
                }
            }
            ReadOnlySpan<byte> referenceName = "Type"u8;
            int referenceNameOffset = includeReference ? dataCursor : 0;
            if (includeReference)
                dataCursor = ScriptPacketWire.Align8(dataCursor + referenceName.Length);
            int nameOffset = dataCursor;
            ReadOnlySpan<byte> name = "ImplicitBatch"u8;
            int usedBytes = nameOffset + name.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    Owner,
                    _ownerRevision,
                    _fixedRevision,
                    32,
                    0,
                    0,
                    checked((uint)dynamicOffset),
                    checked((uint)fieldIds.Length),
                    checked((uint)referencesOffset),
                    includeReference ? 1U : 0U,
                    checked((uint)nameOffset),
                    checked((uint)name.Length)));
            for (int index = 0; index < fieldIds.Length; index++)
            {
                uint fieldId = fieldIds[index];
                FieldState field = _fields[fieldId];
                ScriptDynamicFieldFlags flags = field.Flags;
                if (ReturnResolvedReference && fieldId == FieldA)
                    flags |= ScriptDynamicFieldFlags.ContainsReferences;
                ScriptPacketWire.WriteDynamicField(
                    packet.Slice(dynamicOffset + index * ScriptPacketWire.DynamicFieldSize),
                    new ScriptDynamicFieldRecord(
                        fieldId,
                        field.Encoding,
                        flags,
                        field.Revision,
                        metadataOnly ? 0 : checked((uint)dataOffsets[index]),
                        metadataOnly ? 0 : checked((uint)field.Bytes.Length)));
                if (!metadataOnly)
                    field.Bytes.CopyTo(packet[dataOffsets[index]..]);
            }
            if (includeReference)
            {
                ScriptPacketWire.WriteResolvedReference(
                    packet.Slice(referencesOffset),
                    new ScriptResolvedReferenceRecord(
                        1,
                        FieldA,
                        0,
                        ScriptResolvedReferenceRole.DynamicElement,
                        ScriptResolvedReferenceFlags.NamePresent,
                        1,
                        0x500,
                        0x600,
                        0x700,
                        0,
                        checked((uint)referenceNameOffset),
                        checked((uint)referenceName.Length)));
                referenceName.CopyTo(packet[referenceNameOffset..]);
            }
            name.CopyTo(packet[nameOffset..]);
            ScriptPacketFlags responseFlags = ScriptPacketFlags.Response;
            if (ResetCachesOnNextFetch)
            {
                ResetCachesOnNextFetch = false;
                responseFlags |= ScriptPacketFlags.ResetCaches;
            }
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                responseFlags,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                dynamicOffset,
                usedBytes - dynamicOffset);
        }

        private uint WriteFixedFetch(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptOwnerKey owner)
        {
            bool secondOwner = owner == SecondOwner;
            Operations.Add(secondOwner ? "FETCH:fixed:second" : "FETCH:fixed");
            if (secondOwner)
                SecondOwnerFixedFetchCount++;
            int fixedOffset = ScriptPacketWire.Align8(
                ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize);
            const int fixedLength = sizeof(ulong);
            int nameOffset = ScriptPacketWire.Align8(fixedOffset + fixedLength);
            ReadOnlySpan<byte> name = "ImplicitBatch"u8;
            int usedBytes = nameOffset + name.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    owner,
                    secondOwner ? _secondOwnerRevision : _ownerRevision,
                    secondOwner ? _secondFixedRevision : _fixedRevision,
                    secondOwner ? 52UL : 32UL,
                    checked((uint)fixedOffset),
                    fixedLength,
                    0,
                    0,
                    0,
                    0,
                    checked((uint)nameOffset),
                    checked((uint)name.Length)));
            if (secondOwner)
                _secondFixedBytes.CopyTo(packet[fixedOffset..]);
            else
                _fixedBytes.CopyTo(packet[fixedOffset..]);
            name.CopyTo(packet[nameOffset..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                fixedOffset,
                usedBytes - fixedOffset);
        }

        private uint WriteFixedFetch(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptFetchQuery query)
        {
            if ((query.Flags & ScriptFetchFlags.Fixed) == 0)
                throw new InvalidOperationException("Empty FETCH did not request fixed bytes.");
            bool metadataOnly = (query.Flags & ScriptFetchFlags.MetadataOnly) != 0;
            bool resolveReferences =
                (query.Flags & ScriptFetchFlags.ResolveReferences) != 0;
            Operations.Add(metadataOnly ? "FETCH-METADATA:FIXED" : "FETCH:fixed");

            int payloadOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize;
            int referencesOffset = resolveReferences ? payloadOffset : 0;
            int cursor = resolveReferences
                ? referencesOffset + ScriptPacketWire.ResolvedReferenceSize
                : payloadOffset;
            int fixedOffset = metadataOnly
                ? 0
                : ScriptPacketWire.Align8(cursor);
            if (!metadataOnly)
                cursor = fixedOffset + _fixedBytes.Length;
            int nameOffset = ScriptPacketWire.Align8(cursor);
            ReadOnlySpan<byte> name = "ImplicitBatch"u8;
            int usedBytes = nameOffset + name.Length;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerSnapshot(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerSnapshot(
                    Owner,
                    _ownerRevision,
                    _fixedRevision,
                    32,
                    metadataOnly ? 0 : checked((uint)fixedOffset),
                    metadataOnly ? 0 : checked((uint)_fixedBytes.Length),
                    0,
                    0,
                    resolveReferences ? checked((uint)referencesOffset) : 0,
                    resolveReferences ? 1U : 0,
                    checked((uint)nameOffset),
                    checked((uint)name.Length)));
            if (resolveReferences)
            {
                ScriptPacketWire.WriteResolvedReference(
                    packet.Slice(referencesOffset),
                    new ScriptResolvedReferenceRecord(
                        1,
                        FixedField,
                        0,
                        ScriptResolvedReferenceRole.Fixed,
                        ScriptResolvedReferenceFlags.Null,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0,
                        0));
            }
            if (!metadataOnly)
                _fixedBytes.CopyTo(packet[fixedOffset..]);
            name.CopyTo(packet[nameOffset..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                payloadOffset,
                usedBytes - payloadOffset);
        }

        private uint WritePatch(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptPatchOwnerRecord owner = ScriptPacketWire.ReadPatchOwner(
                packet.Slice(ScriptPacketWire.HeaderSize));
            if (owner.Owner == SecondOwner)
                return WriteSecondOwnerFixedPatch(packet, request, owner);
            if (owner.Owner != Owner || owner.ExpectedOwnerRevision != _ownerRevision)
                throw new InvalidOperationException("Unexpected implicit-batch PATCH owner.");
            PatchCount++;
            if (RejectNextPatch)
            {
                RejectNextPatch = false;
                return WriteFailure(packet, request, "injected revision conflict"u8);
            }

            var mutations = new ScriptMutationPatchRecord[owner.PatchCount];
            var fieldIds = new uint[owner.PatchCount];
            var resultRevisions = new ulong[owner.PatchCount];
            bool changed = false;
            for (int index = 0; index < mutations.Length; index++)
            {
                ScriptMutationPatchRecord mutation = ScriptPacketWire.ReadMutationPatch(
                    packet.Slice(
                        checked((int)owner.PatchesOffset) +
                        index * ScriptPacketWire.MutationPatchSize));
                byte[] value = packet.Slice(
                    checked((int)mutation.ValueOffset),
                    checked((int)mutation.ValueLength)).ToArray();
                if (mutation.FieldId == FixedReferenceField)
                {
                    if (mutation.ExpectedFieldRevision != _fixedRevision || value.Length != 2)
                    {
                        throw new InvalidOperationException(
                            "Unexpected implicit-batch fixed field revision or width.");
                    }
                    if (!_fixedBytes.AsSpan(SecondFixedOffset, value.Length).SequenceEqual(value))
                    {
                        value.CopyTo(_fixedBytes, SecondFixedOffset);
                        _fixedRevision++;
                        changed = true;
                    }
                    resultRevisions[index] = _fixedRevision;
                }
                else
                {
                    FieldState field = _fields[mutation.FieldId];
                    if (mutation.ExpectedFieldRevision != field.Revision)
                        throw new InvalidOperationException("Unexpected implicit-batch field revision.");
                    if (!field.Bytes.AsSpan().SequenceEqual(value))
                    {
                        ScriptDynamicFieldFlags flags =
                            field.Encoding == ScriptDynamicEncoding.Opaque
                                ? field.Flags
                                : value.Length >= sizeof(int) &&
                                    BinaryPrimitives.ReadInt32LittleEndian(value) == -1
                                    ? field.Flags | ScriptDynamicFieldFlags.IsNull
                                    : field.Flags & ~ScriptDynamicFieldFlags.IsNull;
                        field = new FieldState(
                            value,
                            field.Revision + 1,
                            field.Encoding,
                            flags);
                        _fields[mutation.FieldId] = field;
                        changed = true;
                    }
                    resultRevisions[index] = field.Revision;
                }
                mutations[index] = mutation;
                fieldIds[index] = mutation.FieldId;
            }
            PatchedFieldIds.Add(fieldIds);
            Operations.Add($"PATCH:{string.Join(',', fieldIds)}");
            ScriptPacketFlags responseFlags = ScriptPacketFlags.Response;
            if (ResetCachesOnNextPatch)
            {
                ResetCachesOnNextPatch = false;
                responseFlags |= ScriptPacketFlags.ResetCaches;
                if (MutateSecondOwnerOnResetPatch)
                {
                    MutateSecondOwnerOnResetPatch = false;
                    _secondFixedBytes[0] = 0x77;
                    _secondOwnerRevision++;
                    _secondFixedRevision++;
                }
            }
            if (changed)
            {
                _ownerRevision++;
                _storageEpoch++;
            }

            int resultsOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize;
            int usedBytes = resultsOffset + mutations.Length * ScriptPacketWire.PatchResultSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(
                    Owner,
                    _ownerRevision,
                    _fixedRevision,
                    32,
                    checked((uint)resultsOffset),
                    checked((uint)mutations.Length)));
            for (int index = 0; index < mutations.Length; index++)
            {
                ScriptPacketWire.WritePatchResult(
                    packet.Slice(resultsOffset + index * ScriptPacketWire.PatchResultSize),
                    new ScriptPatchResultRecord(
                        mutations[index].FieldId,
                        resultRevisions[index]));
            }
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                responseFlags,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                usedBytes - resultsOffset);
        }

        private uint WriteSecondOwnerFixedPatch(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptPatchOwnerRecord owner)
        {
            if (owner.PatchCount != 1)
                throw new InvalidOperationException("Unexpected second-owner PATCH request.");
            ScriptMutationPatchRecord mutation = ScriptPacketWire.ReadMutationPatch(
                packet.Slice(checked((int)owner.PatchesOffset)));
            if (mutation.FieldId != FixedReferenceField)
                throw new InvalidOperationException("Unexpected second-owner fixed PATCH field.");
            PatchCount++;
            SecondOwnerPatchCount++;
            Operations.Add("PATCH:fixed:second");
            SecondOwnerRequestedOwnerRevision = owner.ExpectedOwnerRevision;
            SecondOwnerRequestedFieldRevision = mutation.ExpectedFieldRevision;
            if (owner.ExpectedOwnerRevision != _secondOwnerRevision ||
                mutation.ExpectedFieldRevision != _secondFixedRevision)
            {
                return WriteFailure(packet, request, "second-owner revision conflict"u8);
            }
            byte[] value = packet.Slice(
                checked((int)mutation.ValueOffset),
                checked((int)mutation.ValueLength)).ToArray();
            if (value.Length != 2)
                throw new InvalidOperationException("Unexpected second-owner fixed PATCH width.");
            bool changed = !_secondFixedBytes.AsSpan(
                SecondFixedOffset,
                value.Length).SequenceEqual(value);
            value.CopyTo(_secondFixedBytes, SecondFixedOffset);
            if (changed)
            {
                _secondOwnerRevision++;
                _secondFixedRevision++;
                _storageEpoch++;
            }

            int resultsOffset = ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize;
            int usedBytes = resultsOffset + ScriptPacketWire.PatchResultSize;
            packet[..usedBytes].Clear();
            ScriptPacketWire.WriteOwnerRevision(
                packet.Slice(ScriptPacketWire.HeaderSize),
                new ScriptOwnerRevisionRecord(
                    SecondOwner,
                    _secondOwnerRevision,
                    _secondFixedRevision,
                    52,
                    checked((uint)resultsOffset),
                    1));
            ScriptPacketWire.WritePatchResult(
                packet.Slice(resultsOffset),
                new ScriptPatchResultRecord(
                    FixedReferenceField,
                    _secondFixedRevision));
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.Ok,
                ScriptPacketFlags.Response,
                usedBytes,
                1,
                ScriptPacketWire.HeaderSize,
                resultsOffset,
                ScriptPacketWire.PatchResultSize);
        }

        private uint WriteFailure(
            Span<byte> packet,
            ScriptPacketHeader request,
            ReadOnlySpan<byte> detail)
        {
            int usedBytes = ScriptPacketWire.HeaderSize + detail.Length;
            packet[..usedBytes].Clear();
            detail.CopyTo(packet[ScriptPacketWire.HeaderSize..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.RevisionConflict,
                ScriptPacketFlags.Response | ScriptPacketFlags.Fatal,
                usedBytes,
                0,
                0,
                ScriptPacketWire.HeaderSize,
                detail.Length);
        }

        private uint WriteInstallRejected(Span<byte> packet, ScriptPacketHeader request)
        {
            ScriptInstallHandleRequestRecord install =
                ScriptPacketWire.ReadInstallHandleRequest(
                    packet.Slice(ScriptPacketWire.HeaderSize));
            InstallCount++;
            InstallExpectedGraphRevision = install.ExpectedGraphRevision;
            ReadOnlySpan<byte> detail = "rejected"u8;
            int usedBytes = ScriptPacketWire.HeaderSize + detail.Length;
            packet[..usedBytes].Clear();
            detail.CopyTo(packet[ScriptPacketWire.HeaderSize..]);
            return WriteHeader(
                packet,
                request,
                ScriptPacketStatus.HandleRejected,
                ScriptPacketFlags.Response,
                usedBytes,
                0,
                0,
                ScriptPacketWire.HeaderSize,
                detail.Length);
        }

        private uint WriteHeader(
            Span<byte> packet,
            ScriptPacketHeader request,
            ScriptPacketStatus status,
            ScriptPacketFlags flags,
            int usedBytes,
            int recordCount,
            int recordsOffset,
            int payloadOffset,
            int payloadLength)
        {
            ScriptPacketWire.WriteHeader(
                packet,
                new ScriptPacketHeader(
                    request.Opcode,
                    flags,
                    status,
                    checked((uint)usedBytes),
                    checked((uint)usedBytes),
                    checked((uint)recordCount),
                    checked((uint)recordsOffset),
                    checked((uint)payloadOffset),
                    checked((uint)payloadLength),
                    request.RequestId,
                    request.TransactionId,
                    _storageEpoch));
            return (uint)status;
        }

        private sealed record FieldState(
            byte[] Bytes,
            ulong Revision,
            ScriptDynamicEncoding Encoding,
            ScriptDynamicFieldFlags Flags);
    }
}
