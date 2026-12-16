namespace Acacia.Engine;

internal static class ScriptPacketRequests
{
    internal static ScriptPacketRequest Fetch(
        ScriptOwnerKey owner,
        ulong knownOwnerRevision,
        ReadOnlySpan<uint> fieldIds,
        ScriptFetchFlags flags,
        ulong requestId
    )
    {
        owner.Validate();
        RequireRequestId(requestId);
        if (
            (
                flags
                & ~(
                    ScriptFetchFlags.Fixed
                    | ScriptFetchFlags.AllDynamic
                    | ScriptFetchFlags.ResolveReferences
                    | ScriptFetchFlags.MetadataOnly
                )
            ) != 0
        )
            throw new ArgumentOutOfRangeException(nameof(flags));
        if (fieldIds.Length > ushort.MaxValue || fieldIds.Length > ScriptPacketWire.MaxQueriesOrPatches)
            throw new ArgumentOutOfRangeException(nameof(fieldIds));
        RequireAscendingFieldIds(fieldIds, nameof(fieldIds));
        int recordsOffset = ScriptPacketWire.HeaderSize;
        int fieldIdsOffset = fieldIds.IsEmpty
            ? 0
            : ScriptPacketWire.Align8(recordsOffset + ScriptPacketWire.FetchQuerySize);
        int used = fieldIds.IsEmpty
            ? recordsOffset + ScriptPacketWire.FetchQuerySize
            : checked(fieldIdsOffset + fieldIds.Length * sizeof(uint));
        RequirePacketSize(used);
        var bytes = new byte[used];
        ScriptPacketWire.WriteFetchQuery(
            bytes.AsSpan(recordsOffset),
            new ScriptFetchQuery(
                owner,
                knownOwnerRevision,
                checked((uint)fieldIdsOffset),
                checked((ushort)fieldIds.Length),
                flags
            )
        );
        for (int index = 0; index < fieldIds.Length; index++)
        {
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(
                bytes.AsSpan(fieldIdsOffset + index * sizeof(uint)),
                fieldIds[index]
            );
        }
        ScriptPacketWire.WriteHeader(
            bytes,
            new ScriptPacketHeader(
                ScriptPacketOpcode.Fetch,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)used),
                0,
                1,
                checked((uint)recordsOffset),
                checked((uint)fieldIdsOffset),
                fieldIds.IsEmpty ? 0 : checked((uint)(used - fieldIdsOffset)),
                requestId,
                0,
                0
            )
        );
        return new ScriptPacketRequest(bytes);
    }

    internal static ScriptPacketRequest PatchNonReference(
        ScriptOwnerKey owner,
        ulong expectedOwnerRevision,
        ReadOnlySpan<ScriptFieldPatch> patches,
        ulong requestId
    )
    {
        owner.Validate();
        RequireRequestId(requestId);
        if (expectedOwnerRevision == 0)
            throw new ArgumentOutOfRangeException(nameof(expectedOwnerRevision));
        if (patches.IsEmpty || patches.Length > ScriptPacketWire.MaxQueriesOrPatches)
            throw new ArgumentOutOfRangeException(nameof(patches));
        RequireAscendingPatches(patches);
        int ownerOffset = ScriptPacketWire.HeaderSize;
        int patchesOffset = ScriptPacketWire.Align8(ownerOffset + ScriptPacketWire.PatchOwnerSize);
        int cursor = ScriptPacketWire.Align8(
            checked(patchesOffset + patches.Length * ScriptPacketWire.MutationPatchSize)
        );
        var valueOffsets = new int[patches.Length];
        long ownerBytes = 0;
        for (int index = 0; index < patches.Length; index++)
        {
            ScriptFieldPatch patch = patches[index];
            if (patch.Flags != ScriptMutationPatchFlags.None)
            {
                throw new ArgumentException(
                    "PATCH_NON_REFERENCE does not accept detached-reference patch flags.",
                    nameof(patches)
                );
            }
            if (patch.Value.Length > ScriptPacketWire.MaxDynamicFieldBytes)
                throw new ArgumentOutOfRangeException(nameof(patches));
            if (patch.ExpectedFieldRevision == 0)
                throw new ArgumentException("PATCH_NON_REFERENCE requires nonzero field revisions.", nameof(patches));
            ownerBytes = checked(ownerBytes + patch.Value.Length);
            if (patch.Value.IsEmpty)
                continue;
            cursor = ScriptPacketWire.Align8(cursor);
            valueOffsets[index] = cursor;
            cursor = checked(cursor + patch.Value.Length);
        }
        if (ownerBytes > ScriptPacketWire.MaxOwnerBytes)
            throw new ArgumentOutOfRangeException(nameof(patches));
        int used = cursor;
        RequirePacketSize(used);
        var bytes = new byte[used];
        ScriptPacketWire.WritePatchOwner(
            bytes.AsSpan(ownerOffset),
            new ScriptPatchOwnerRecord(
                owner,
                expectedOwnerRevision,
                checked((uint)patchesOffset),
                checked((uint)patches.Length)
            )
        );
        for (int index = 0; index < patches.Length; index++)
        {
            ScriptFieldPatch patch = patches[index];
            int valueOffset = valueOffsets[index];
            ScriptPacketWire.WriteMutationPatch(
                bytes.AsSpan(patchesOffset + index * ScriptPacketWire.MutationPatchSize),
                new ScriptMutationPatchRecord(
                    patch.FieldId,
                    patch.Flags,
                    patch.ExpectedFieldRevision,
                    checked((uint)valueOffset),
                    checked((uint)patch.Value.Length)
                )
            );
            if (valueOffset != 0)
                patch.Value.Span.CopyTo(bytes.AsSpan(valueOffset));
        }
        ScriptPacketWire.WriteHeader(
            bytes,
            new ScriptPacketHeader(
                ScriptPacketOpcode.PatchNonReference,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)used),
                0,
                1,
                checked((uint)ownerOffset),
                checked((uint)patchesOffset),
                checked((uint)(used - patchesOffset)),
                requestId,
                0,
                0
            )
        );
        return new ScriptPacketRequest(bytes);
    }

    internal static ScriptPacketRequest InstallHandles(
        ReadOnlySpan<ScriptInstallHandleRequestRecord> records,
        ulong requestId
    )
    {
        RequireRequestId(requestId);
        if (records.IsEmpty || records.Length > ScriptPacketWire.MaxQueriesOrPatches)
            throw new ArgumentOutOfRangeException(nameof(records));
        for (int index = 0; index < records.Length; index++)
        {
            records[index].Owner.Validate();
            if (records[index].CandidateHandle == 0 || records[index].ExpectedGraphRevision == 0)
                throw new ArgumentOutOfRangeException(nameof(records));
            if (index != 0 && records[index - 1].Owner.CompareTo(records[index].Owner) >= 0)
                throw new ArgumentException("Handle-install owners must be unique and ascending.", nameof(records));
        }
        int recordsOffset = ScriptPacketWire.HeaderSize;
        int used = checked(recordsOffset + records.Length * ScriptPacketWire.InstallHandleRequestSize);
        RequirePacketSize(used);
        var bytes = new byte[used];
        for (int index = 0; index < records.Length; index++)
        {
            ScriptPacketWire.WriteInstallHandleRequest(
                bytes.AsSpan(recordsOffset + index * ScriptPacketWire.InstallHandleRequestSize),
                records[index]
            );
        }
        ScriptPacketWire.WriteHeader(
            bytes,
            new ScriptPacketHeader(
                ScriptPacketOpcode.InstallHandles,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)used),
                0,
                checked((uint)records.Length),
                checked((uint)recordsOffset),
                0,
                0,
                requestId,
                0,
                0
            )
        );
        return new ScriptPacketRequest(bytes);
    }

    internal static ScriptPacketRequest TransactionHeader(
        ScriptPacketOpcode opcode,
        ulong requestId,
        ulong transactionId
    )
    {
        RequireRequestId(requestId);
        if (opcode is not ScriptPacketOpcode.FetchPrepared and not ScriptPacketOpcode.Abort)
        {
            throw new ArgumentOutOfRangeException(nameof(opcode));
        }
        if (transactionId == 0)
            throw new ArgumentOutOfRangeException(nameof(transactionId));
        var bytes = new byte[ScriptPacketWire.HeaderSize];
        ScriptPacketWire.WriteHeader(
            bytes,
            new ScriptPacketHeader(
                opcode,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                ScriptPacketWire.HeaderSize,
                0,
                0,
                0,
                0,
                0,
                requestId,
                transactionId,
                0
            )
        );
        return new ScriptPacketRequest(bytes);
    }

    internal static ScriptPacketRequest Prepare(
        ScriptOwnerKey owner,
        ulong expectedOwnerRevision,
        ulong expectedGraphRevision,
        ulong externalTableOwnerId,
        IReadOnlyList<ScriptFieldPatch> patches,
        IReadOnlyList<ScriptAdoptionNodeData> nodes,
        ulong requestId
    )
    {
        owner.Validate();
        RequireRequestId(requestId);
        ArgumentNullException.ThrowIfNull(patches);
        ArgumentNullException.ThrowIfNull(nodes);
        if (patches.Count == 0 || patches.Count > ScriptPacketWire.MaxQueriesOrPatches)
            throw new ArgumentOutOfRangeException(nameof(patches));
        if (expectedOwnerRevision == 0 || expectedGraphRevision == 0)
            throw new ArgumentOutOfRangeException(nameof(expectedOwnerRevision));
        if (nodes.Count > ScriptPacketWire.MaxAdoptedNodes)
            throw new ArgumentOutOfRangeException(nameof(nodes));
        uint previousPatchId = 0;
        long stagedOwnerBytes = 0;
        foreach (ScriptFieldPatch patch in patches)
        {
            if (
                patch.FieldId == 0
                || patch.FieldId <= previousPatchId
                || patch.ExpectedFieldRevision == 0
                || (patch.Flags & ~ScriptMutationPatchFlags.DetachedReferenceIds) != 0
                || patch.Value.Length > ScriptPacketWire.MaxDynamicFieldBytes
            )
            {
                throw new ArgumentException("Prepare patches are not canonical.", nameof(patches));
            }
            previousPatchId = patch.FieldId;
            stagedOwnerBytes = checked(stagedOwnerBytes + patch.Value.Length);
        }

        int fieldCount = 0;
        for (int nodeIndex = 0; nodeIndex < nodes.Count; nodeIndex++)
        {
            ScriptAdoptionNodeData node = nodes[nodeIndex]
                ?? throw new ArgumentException("Prepare contains a null adoption node.", nameof(nodes));
            if (
                node.LocalId != checked((uint)nodeIndex + 1)
                || node.ConcreteTypeId == 0
                || node.ExpectedLayoutId == 0
                || node.Reference is null
                || node.DynamicFields is null
                || node.FixedBytes.Length > ScriptPacketWire.MaxFixedBlobBytes
            )
            {
                throw new ArgumentException("Prepare adoption nodes are not canonical.", nameof(nodes));
            }
            stagedOwnerBytes = checked(stagedOwnerBytes + node.FixedBytes.Length);
            uint previousFieldId = 0;
            foreach (ScriptAdoptionFieldData field in node.DynamicFields)
            {
                if (
                    field is null
                    || field.FieldId == 0
                    || field.FieldId <= previousFieldId
                    || field.Flags != 0
                    || field.Data.Length > ScriptPacketWire.MaxDynamicFieldBytes
                )
                    throw new ArgumentException("Prepare adoption fields are not canonical.", nameof(nodes));
                previousFieldId = field.FieldId;
                fieldCount = checked(fieldCount + 1);
                stagedOwnerBytes = checked(stagedOwnerBytes + field.Data.Length);
            }
        }
        if (stagedOwnerBytes > ScriptPacketWire.MaxOwnerBytes)
            throw new ArgumentOutOfRangeException(nameof(nodes));
        if (fieldCount > ScriptPacketWire.MaxPhaseEntries)
            throw new ArgumentOutOfRangeException(nameof(nodes));

        int prepareOffset = ScriptPacketWire.HeaderSize;
        int patchesOffset = ScriptPacketWire.Align8(prepareOffset + ScriptPacketWire.PrepareSize);
        int nodesOffset =
            nodes.Count == 0
                ? 0
                : ScriptPacketWire.Align8(checked(patchesOffset + patches.Count * ScriptPacketWire.MutationPatchSize));
        int nodeFieldsOffset =
            fieldCount == 0
                ? 0
                : ScriptPacketWire.Align8(
                    checked(
                        (
                            nodesOffset == 0
                                ? patchesOffset + patches.Count * ScriptPacketWire.MutationPatchSize
                                : nodesOffset + nodes.Count * ScriptPacketWire.AdoptNodeSize
                        )
                    )
                );
        int metadataEnd =
            nodeFieldsOffset != 0 ? checked(nodeFieldsOffset + fieldCount * ScriptPacketWire.AdoptFieldSize)
            : nodesOffset != 0 ? checked(nodesOffset + nodes.Count * ScriptPacketWire.AdoptNodeSize)
            : checked(patchesOffset + patches.Count * ScriptPacketWire.MutationPatchSize);
        int cursor = ScriptPacketWire.Align8(metadataEnd);
        var patchValueOffsets = new int[patches.Count];
        for (int index = 0; index < patches.Count; index++)
        {
            if (patches[index].Value.IsEmpty)
                continue;
            cursor = ScriptPacketWire.Align8(cursor);
            patchValueOffsets[index] = cursor;
            cursor = checked(cursor + patches[index].Value.Length);
        }
        var nodeFixedOffsets = new int[nodes.Count];
        var nodeFieldOffsets = new int[fieldCount];
        int flattenedFieldIndex = 0;
        for (int nodeIndex = 0; nodeIndex < nodes.Count; nodeIndex++)
        {
            ScriptAdoptionNodeData node = nodes[nodeIndex];
            if (!node.FixedBytes.IsEmpty)
            {
                cursor = ScriptPacketWire.Align8(cursor);
                nodeFixedOffsets[nodeIndex] = cursor;
                cursor = checked(cursor + node.FixedBytes.Length);
            }
            foreach (ScriptAdoptionFieldData field in node.DynamicFields)
            {
                if (!field.Data.IsEmpty)
                {
                    cursor = ScriptPacketWire.Align8(cursor);
                    nodeFieldOffsets[flattenedFieldIndex] = cursor;
                    cursor = checked(cursor + field.Data.Length);
                }
                flattenedFieldIndex++;
            }
        }
        int used = cursor;
        RequirePacketSize(used);
        var bytes = new byte[used];
        ScriptPacketWire.WritePrepare(
            bytes.AsSpan(prepareOffset),
            new ScriptPrepareRecord(
                owner,
                expectedOwnerRevision,
                expectedGraphRevision,
                externalTableOwnerId,
                checked((uint)patchesOffset),
                checked((uint)patches.Count),
                checked((uint)nodesOffset),
                checked((uint)nodes.Count),
                checked((uint)nodeFieldsOffset),
                checked((uint)fieldCount)
            )
        );
        for (int index = 0; index < patches.Count; index++)
        {
            ScriptFieldPatch patch = patches[index];
            int valueOffset = patchValueOffsets[index];
            ScriptPacketWire.WriteMutationPatch(
                bytes.AsSpan(patchesOffset + index * ScriptPacketWire.MutationPatchSize),
                new ScriptMutationPatchRecord(
                    patch.FieldId,
                    patch.Flags,
                    patch.ExpectedFieldRevision,
                    checked((uint)valueOffset),
                    checked((uint)patch.Value.Length)
                )
            );
            if (valueOffset != 0)
                patch.Value.Span.CopyTo(bytes.AsSpan(valueOffset));
        }
        flattenedFieldIndex = 0;
        for (int nodeIndex = 0; nodeIndex < nodes.Count; nodeIndex++)
        {
            ScriptAdoptionNodeData node = nodes[nodeIndex];
            int fixedOffset = nodeFixedOffsets[nodeIndex];
            ScriptPacketWire.WriteAdoptNode(
                bytes.AsSpan(nodesOffset + nodeIndex * ScriptPacketWire.AdoptNodeSize),
                new ScriptAdoptNodeRecord(
                    node.LocalId,
                    checked((uint)flattenedFieldIndex),
                    node.ConcreteTypeId,
                    node.ExpectedLayoutId,
                    checked((uint)fixedOffset),
                    checked((uint)node.FixedBytes.Length),
                    checked((uint)node.DynamicFields.Count)
                )
            );
            if (fixedOffset != 0)
                node.FixedBytes.Span.CopyTo(bytes.AsSpan(fixedOffset));
            foreach (ScriptAdoptionFieldData field in node.DynamicFields)
            {
                int dataOffset = nodeFieldOffsets[flattenedFieldIndex];
                ScriptPacketWire.WriteAdoptField(
                    bytes.AsSpan(nodeFieldsOffset + flattenedFieldIndex * ScriptPacketWire.AdoptFieldSize),
                    new ScriptAdoptFieldRecord(
                        node.LocalId,
                        field.FieldId,
                        checked((uint)dataOffset),
                        checked((uint)field.Data.Length),
                        field.Flags
                    )
                );
                if (dataOffset != 0)
                    field.Data.Span.CopyTo(bytes.AsSpan(dataOffset));
                flattenedFieldIndex++;
            }
        }
        ScriptPacketWire.WriteHeader(
            bytes,
            new ScriptPacketHeader(
                ScriptPacketOpcode.Prepare,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)used),
                0,
                1,
                checked((uint)prepareOffset),
                checked((uint)patchesOffset),
                checked((uint)(used - patchesOffset)),
                requestId,
                0,
                0
            )
        );
        return new ScriptPacketRequest(bytes);
    }

    internal static ScriptPacketRequest Commit(
        ScriptCommitBodyRecord body,
        IReadOnlyList<ScriptCommitHandleRecord> handles,
        ulong requestId,
        ulong transactionId
    )
    {
        RequireRequestId(requestId);
        if (transactionId == 0)
            throw new ArgumentOutOfRangeException(nameof(transactionId));
        ArgumentNullException.ThrowIfNull(handles);
        if (handles.Count > ScriptPacketWire.MaxAdoptedNodes || body.HandleCount != handles.Count || body.Flags != 0)
        {
            throw new ArgumentOutOfRangeException(nameof(handles));
        }
        int bodyOffset = ScriptPacketWire.HeaderSize;
        int handlesOffset =
            handles.Count == 0 ? 0 : ScriptPacketWire.Align8(bodyOffset + ScriptPacketWire.CommitBodySize);
        if (body.HandlesOffset != handlesOffset)
            throw new ArgumentException("Commit body handle offset is not canonical.", nameof(body));
        int used =
            handles.Count == 0
                ? bodyOffset + ScriptPacketWire.CommitBodySize
                : checked(handlesOffset + handles.Count * ScriptPacketWire.CommitHandleSize);
        RequirePacketSize(used);
        var bytes = new byte[used];
        ScriptPacketWire.WriteCommitBody(bytes.AsSpan(bodyOffset), body);
        uint previousLocalId = 0;
        for (int index = 0; index < handles.Count; index++)
        {
            ScriptCommitHandleRecord handle = handles[index];
            if (handle.LocalId <= previousLocalId || handle.Flags != 0)
                throw new ArgumentException("Commit handles are not ascending by local ID.", nameof(handles));
            previousLocalId = handle.LocalId;
            ScriptPacketWire.WriteCommitHandle(
                bytes.AsSpan(handlesOffset + index * ScriptPacketWire.CommitHandleSize),
                handle
            );
        }
        ScriptPacketWire.WriteHeader(
            bytes,
            new ScriptPacketHeader(
                ScriptPacketOpcode.Commit,
                ScriptPacketFlags.None,
                ScriptPacketStatus.Ok,
                checked((uint)used),
                0,
                1,
                checked((uint)bodyOffset),
                checked((uint)handlesOffset),
                handlesOffset == 0 ? 0 : checked((uint)(used - handlesOffset)),
                requestId,
                transactionId,
                0
            )
        );
        return new ScriptPacketRequest(bytes);
    }

    private static void RequireAscendingFieldIds(ReadOnlySpan<uint> fieldIds, string parameterName)
    {
        uint previous = 0;
        foreach (uint fieldId in fieldIds)
        {
            if (fieldId == 0 || fieldId <= previous)
                throw new ArgumentException("Field IDs must be nonzero, unique, and ascending.", parameterName);
            previous = fieldId;
        }
    }

    private static void RequireAscendingPatches(ReadOnlySpan<ScriptFieldPatch> patches)
    {
        uint previous = 0;
        foreach (ScriptFieldPatch patch in patches)
        {
            if (patch.FieldId == 0 || patch.FieldId <= previous)
                throw new ArgumentException("Patch field IDs must be nonzero, unique, and ascending.", nameof(patches));
            previous = patch.FieldId;
        }
    }

    private static void RequireRequestId(ulong requestId)
    {
        if (requestId == 0)
            throw new ArgumentOutOfRangeException(nameof(requestId));
    }

    private static void RequirePacketSize(int used)
    {
        if (used < ScriptPacketWire.HeaderSize || used > ScriptPacketWire.MaxPacketBytes)
            throw new ArgumentOutOfRangeException(nameof(used), "Request exceeds the script packet ABI limit.");
    }
}
