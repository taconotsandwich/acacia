using System.Text;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

internal sealed partial class ScriptOwnerCache
{
    private ScriptOwnerCache ResolveResponseTarget(
        ScriptPacketHeader header,
        bool ownMutation,
        bool ownMutationChanged,
        out bool reset
    )
    {
        if (header.StorageEpoch == 0)
        {
            EvictAll();
            throw new ScriptDispatchFatalException(
                "A successful script packet response requires a nonzero storage epoch."
            );
        }
        reset = (header.Flags & ScriptPacketFlags.ResetCaches) != 0;
        lock (RegistryGate)
        {
            if (_storageEpoch != 0)
            {
                if (header.StorageEpoch < _storageEpoch)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException("Script packet storage epoch regressed.");
                }
                ulong delta = header.StorageEpoch - _storageEpoch;
                if (ownMutation && ownMutationChanged && delta == 0)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException(
                        "A changed script PATCH response did not advance storage epoch."
                    );
                }
                if (
                    ownMutation
                        ? ownMutationChanged
                            ? delta > 1
                            : delta != 0
                        : delta != 0
                )
                    reset = true;
            }
            if (!reset)
            {
                _storageEpoch = header.StorageEpoch;
                return this;
            }
            foreach (ScriptOwnerCache cache in Registry.Values)
                cache.MarkEvicted();
            Registry.Clear();
            RegistryByEntity.Clear();
            _storageEpoch = header.StorageEpoch;
            var replacement = new ScriptOwnerCache(Owner, _transport);
            Registry.Add(Owner, replacement);
            IndexOwnerLocked(Owner);
            return replacement;
        }
    }

    private static void IndexOwnerLocked(ScriptOwnerKey owner)
    {
        if (!RegistryByEntity.TryGetValue(owner.EntityBits, out HashSet<ScriptOwnerKey>? owners))
        {
            owners = new HashSet<ScriptOwnerKey>();
            RegistryByEntity.Add(owner.EntityBits, owners);
        }
        owners.Add(owner);
    }

    private static void UnindexOwnerLocked(ScriptOwnerKey owner)
    {
        if (!RegistryByEntity.TryGetValue(owner.EntityBits, out HashSet<ScriptOwnerKey>? owners))
            return;
        owners.Remove(owner);
        if (owners.Count == 0)
            RegistryByEntity.Remove(owner.EntityBits);
    }

    private void HandleFailure(ScriptPacketException error)
    {
        if (error.Fatal)
        {
            EvictAll();
            return;
        }
        if (error.Status is ScriptPacketStatus.IdentityMismatch or ScriptPacketStatus.NotFound)
        {
            ResetData();
        }
    }

    private void RequireActive()
    {
        if (_poisoned)
            throw new ScriptDispatchFatalException($"Script owner cache is poisoned: {_poisonReason}");
        if (_evicted)
            throw new InvalidOperationException("Script owner cache was evicted and must be reacquired.");
    }

    private byte[] RequireFixedBytes()
    {
        RequireActive();
        return _fixedFetched
            ? _pendingFixedBytes ?? _fixedBytes ?? Array.Empty<byte>()
            : throw new InvalidOperationException("Script fixed bytes have not been fetched.");
    }

    private byte[] RequireCommittedFixedBytes()
    {
        RequireActive();
        return _fixedFetched
            ? _fixedBytes ?? Array.Empty<byte>()
            : throw new InvalidOperationException("Script fixed bytes have not been fetched.");
    }

    private void RemoveResolvedReferencesForRole(ScriptResolvedReferenceRole role)
    {
        ScriptResolvedReferenceKey[] keys = _resolvedReferences.Keys.Where(key => key.Role == role).ToArray();
        foreach (ScriptResolvedReferenceKey key in keys)
            _resolvedReferences.Remove(key);
    }

    private void InvalidateResolvedReferences()
    {
        _resolvedReferences.Clear();
        _resolvedDynamicFields.Clear();
        _resolvedFixedFetched = false;
    }

    private void InvalidateResolvedFixedReferences()
    {
        RemoveResolvedReferencesForRole(ScriptResolvedReferenceRole.Fixed);
        _resolvedFixedFetched = false;
    }

    private void InvalidateResolvedDynamicReferences(uint fieldId)
    {
        RemoveResolvedReferencesForField(fieldId);
        _resolvedDynamicFields.Remove(fieldId);
    }

    private void RemoveResolvedReferencesForField(uint fieldId)
    {
        ScriptResolvedReferenceKey[] keys = _resolvedReferences.Keys.Where(key => key.FieldId == fieldId).ToArray();
        foreach (ScriptResolvedReferenceKey key in keys)
            _resolvedReferences.Remove(key);
    }

    internal static bool ResolvedScopeMatches(
        IReadOnlyDictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue> existing,
        IReadOnlyDictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue> parsed,
        Func<ScriptResolvedReferenceKey, bool> include
    )
    {
        ArgumentNullException.ThrowIfNull(existing);
        ArgumentNullException.ThrowIfNull(parsed);
        ArgumentNullException.ThrowIfNull(include);
        int existingCount = 0;
        int parsedCount = 0;
        foreach ((ScriptResolvedReferenceKey key, ScriptResolvedReferenceValue value) in existing)
        {
            if (!include(key))
                continue;
            existingCount++;
            if (
                !parsed.TryGetValue(key, out ScriptResolvedReferenceValue? candidate)
                || !ResolvedReferenceSemanticallyEquals(value, candidate)
            )
            {
                return false;
            }
        }
        foreach (ScriptResolvedReferenceKey key in parsed.Keys)
        {
            if (include(key))
                parsedCount++;
        }
        return existingCount == parsedCount;
    }

    private static bool ResolvedReferenceSemanticallyEquals(
        ScriptResolvedReferenceValue left,
        ScriptResolvedReferenceValue right
    )
    {
        ScriptResolvedReferenceRecord leftRecord = left.Record;
        ScriptResolvedReferenceRecord rightRecord = right.Record;
        return leftRecord.Flags == rightRecord.Flags
            && leftRecord.ReferenceId == rightRecord.ReferenceId
            && leftRecord.TableOwnerId == rightRecord.TableOwnerId
            && leftRecord.TypeId == rightRecord.TypeId
            && leftRecord.LayoutId == rightRecord.LayoutId
            && leftRecord.GcHandle == rightRecord.GcHandle
            && string.Equals(left.CanonicalTypeName, right.CanonicalTypeName, StringComparison.Ordinal);
    }

    private void MarkEvicted()
    {
        _evicted = true;
        ResetData();
    }

    private void ResetData()
    {
        _fixedBytes = null;
        _pendingFixedBytes = null;
        _fixedFetched = false;
        _dynamicFields.Clear();
        _dynamicMetadata.Clear();
        _resolvedReferences.Clear();
        _resolvedDynamicFields.Clear();
        _resolvedFixedFetched = false;
        OwnerRevision = 0;
        FixedRevision = 0;
        GraphRevision = 0;
        StorageEpoch = 0;
        CanonicalOwnerName = null;
    }

    private static void ValidateFixedRange(int blobLength, int offset, int width, uint fieldId)
    {
        if (offset < 0 || width < 0 || offset > blobLength - width)
        {
            throw new ArgumentOutOfRangeException(
                nameof(offset),
                $"Fixed field {fieldId} range [{offset}, {checked((long)offset + width)}) exceeds owned blob length "
                    + $"{blobLength}."
            );
        }
    }

    private static void ValidateResolvedReference(ScriptResolvedReferenceRecord record, string? canonicalName)
    {
        bool isNull = (record.Flags & ScriptResolvedReferenceFlags.Null) != 0;
        bool hasHandle = (record.Flags & ScriptResolvedReferenceFlags.HandlePresent) != 0;
        bool hasName = (record.Flags & ScriptResolvedReferenceFlags.NamePresent) != 0;
        if (hasName != (canonicalName is not null) || hasHandle != (record.GcHandle != 0))
            throw Malformed("Resolved-reference flags disagree with optional fields.");
        if (isNull)
        {
            if (
                record.ReferenceId != 0
                || record.TableOwnerId != 0
                || record.TypeId != 0
                || record.LayoutId != 0
                || record.GcHandle != 0
                || canonicalName is not null
                || hasHandle
                || hasName
            )
            {
                throw Malformed("Null resolved reference carries nonzero identity state.");
            }
            return;
        }
        if (
            record.ReferenceId == 0
            || record.ReferenceId > ReferenceAttachment.MaxReferenceId
            || record.TableOwnerId == 0
            || record.TypeId == 0
            || record.LayoutId == 0
        )
        {
            throw Malformed("Non-null resolved reference carries an incomplete identity.");
        }
    }

    private static string? DecodeName(ReadOnlySpan<byte> packet, uint offset, uint length, string label)
    {
        if (length == 0)
        {
            if (offset != 0)
                throw Malformed($"{label} has a nonzero offset for an absent name.");
            return null;
        }
        if (length > ScriptPacketWire.MaxUtf8Bytes)
            throw Malformed($"{label} exceeds the UTF-8 ABI limit.");
        ReadOnlySpan<byte> bytes = ScriptPacketWire.Slice(packet, offset, length, 8, label);
        try
        {
            string name = RuntimeReferenceGuards.StrictUtf8.GetString(bytes);
            return name.Length == 0 ? throw Malformed($"{label} is empty.") : name;
        }
        catch (DecoderFallbackException error)
        {
            throw new InvalidDataException($"{label} is not strict UTF-8.", error);
        }
    }

    private static void ValidateFetchCanonicalRanges(
        ReadOnlySpan<byte> packet,
        ScriptPacketHeader header,
        ScriptOwnerSnapshot snapshot,
        IReadOnlyList<(ScriptDynamicFieldRecord Record, byte[] Data)> dynamicFields,
        IReadOnlyList<ScriptResolvedReferenceRecord> references
    )
    {
        int topEnd = checked(ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerSnapshotSize);
        int payloadStart = ScriptPacketWire.Align8(topEnd);
        if (header.PayloadOffset != payloadStart || header.PayloadLength == 0)
            throw Malformed("FETCH payload does not canonically follow the owner snapshot.");
        ScriptPacketWire.RequireZeroPadding(packet, topEnd, payloadStart, "FETCH top-level");
        int cursor = payloadStart;
        RequireCanonicalRange(
            packet,
            ref cursor,
            snapshot.DynamicOffset,
            checked(snapshot.DynamicCount * ScriptPacketWire.DynamicFieldSize),
            "FETCH dynamic metadata"
        );
        RequireCanonicalRange(
            packet,
            ref cursor,
            snapshot.ReferencesOffset,
            checked(snapshot.ReferenceCount * ScriptPacketWire.ResolvedReferenceSize),
            "FETCH resolved-reference metadata"
        );
        RequireCanonicalRange(packet, ref cursor, snapshot.FixedOffset, snapshot.FixedLength, "FETCH fixed bytes");
        foreach ((ScriptDynamicFieldRecord record, _) in dynamicFields)
        {
            RequireCanonicalRange(
                packet,
                ref cursor,
                record.DataOffset,
                record.DataLength,
                $"FETCH dynamic field {record.FieldId}"
            );
        }
        foreach (ScriptResolvedReferenceRecord reference in references)
        {
            RequireCanonicalRange(
                packet,
                ref cursor,
                reference.CanonicalNameOffset,
                reference.CanonicalNameLength,
                $"FETCH resolved reference {reference.OccurrenceId} name"
            );
        }
        RequireCanonicalRange(
            packet,
            ref cursor,
            snapshot.CanonicalNameOffset,
            snapshot.CanonicalNameLength,
            "FETCH owner canonical name"
        );
        if (cursor != packet.Length || header.PayloadLength != checked((uint)(cursor - payloadStart)))
        {
            throw Malformed("FETCH payload has an overlap, gap, or trailing bytes.");
        }
    }

    private static void RequireCanonicalRange(
        ReadOnlySpan<byte> packet,
        ref int cursor,
        uint offset,
        uint length,
        string label
    )
    {
        if (length == 0)
        {
            if (offset != 0)
                throw Malformed($"{label} has a nonzero offset for an empty range.");
            return;
        }
        int aligned = ScriptPacketWire.Align8(cursor);
        ScriptPacketWire.RequireZeroPadding(packet, cursor, aligned, label);
        if (offset != aligned)
            throw Malformed($"{label} does not start at the next canonical aligned offset.");
        int end = checked(aligned + checked((int)length));
        if (end > packet.Length)
            throw Malformed($"{label} exceeds used packet bytes.");
        cursor = end;
    }

    private static void ValidatePatchCanonicalRanges(ScriptPacketResponse response, ScriptOwnerRevisionRecord revision)
    {
        int payloadStart = ScriptPacketWire.Align8(ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize);
        int payloadLength = checked((int)revision.PatchResultCount * ScriptPacketWire.PatchResultSize);
        if (
            revision.PatchResultsOffset != payloadStart
            || response.Header.PayloadOffset != payloadStart
            || response.Header.PayloadLength != payloadLength
            || response.Header.UsedBytes != checked((uint)(payloadStart + payloadLength))
        )
        {
            throw Malformed("PATCH nested result range is not canonical.");
        }
    }

    private static bool ContainsSortedFieldId(ReadOnlySpan<uint> fieldIds, uint fieldId)
    {
        int low = 0;
        int high = fieldIds.Length - 1;
        while (low <= high)
        {
            int middle = low + ((high - low) >> 1);
            uint candidate = fieldIds[middle];
            if (candidate == fieldId)
                return true;
            if (candidate < fieldId)
                low = middle + 1;
            else
                high = middle - 1;
        }
        return false;
    }

    private static bool AllFieldsCached(ScriptOwnerCache cache, ReadOnlySpan<uint> fieldIds)
    {
        foreach (uint fieldId in fieldIds)
        {
            if (!cache._dynamicFields.ContainsKey(fieldId))
                return false;
        }
        return true;
    }

    private static ulong NextRequestId()
    {
        ulong requestId = unchecked((ulong)Interlocked.Increment(ref _requestId));
        if (requestId == 0)
            requestId = unchecked((ulong)Interlocked.Increment(ref _requestId));
        return requestId;
    }

    private static ScriptDispatchFatalException Malformed(string message) =>
        new($"Malformed script owner packet: {message}");
}
