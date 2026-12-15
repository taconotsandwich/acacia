namespace Acacia.Engine;

internal sealed partial class ScriptOwnerCache
{
    internal void WriteBatch(IReadOnlyList<ScriptBatchFieldWrite> writes)
    {
        ArgumentNullException.ThrowIfNull(writes);
        if (writes.Count == 0)
            throw new ArgumentException("A script patch batch cannot be empty.", nameof(writes));
        ScriptBatchFieldWrite[] ordered = writes.OrderBy(static write => write.FieldId).ToArray();
        var seen = new HashSet<uint>();
        foreach (ScriptBatchFieldWrite write in ordered)
        {
            if (write.FieldId == 0 || !seen.Add(write.FieldId))
                throw new ArgumentException(
                    "A script patch batch contains a zero or duplicate field ID.",
                    nameof(writes)
                );
        }
        if (_fixedBlobs is not null && ordered.Any(static write => write.FixedOffset >= 0))
        {
            WriteBatchInFixedBlob(ordered);
            return;
        }

        ScriptOwnerCache cache = this;
        cache.RequireActive();
        bool implicitScope = t_implicitWriteDepth > 0;
        uint[] dynamicFieldIdsToFetch = ordered
            .Where(write =>
                write.FixedOffset < 0 && (!implicitScope || !cache._dynamicFields.ContainsKey(write.FieldId))
            )
            .Select(static write => write.FieldId)
            .ToArray();
        bool requireFixed =
            ordered.Any(static write => write.FixedOffset >= 0) && (!implicitScope || !cache._fixedFetched);
        if (dynamicFieldIdsToFetch.Length > 0 || requireFixed)
        {
            cache = cache.Fetch(
                dynamicFieldIdsToFetch,
                requireFixed ? ScriptFetchFlags.Fixed : ScriptFetchFlags.None,
                requireFixed
            );
        }

        var patches = new ScriptFieldPatch[ordered.Length];
        var fixedFieldIds = new List<uint>();
        var values = new byte[ordered.Length][];
        var dynamicFields = new ScriptCachedDynamicField?[ordered.Length];
        byte[]? stagedFixed = null;
        for (int index = 0; index < ordered.Length; index++)
        {
            ScriptBatchFieldWrite write = ordered[index];
            byte[] value = write.Value.ToArray();
            values[index] = value;
            if (write.FixedOffset >= 0)
            {
                stagedFixed ??= cache.RequireFixedBytes().ToArray();
                ValidateFixedRange(stagedFixed.Length, write.FixedOffset, value.Length, write.FieldId);
                value.CopyTo(stagedFixed, write.FixedOffset);
                patches[index] = new ScriptFieldPatch(
                    write.FieldId,
                    cache.FixedRevision,
                    ScriptMutationPatchFlags.None,
                    value
                );
                fixedFieldIds.Add(write.FieldId);
            }
            else
            {
                ScriptCachedDynamicField field = cache._dynamicFields[write.FieldId];
                dynamicFields[index] = field;
                patches[index] = new ScriptFieldPatch(
                    write.FieldId,
                    field.Revision,
                    ScriptMutationPatchFlags.None,
                    value
                );
            }
        }

        if (t_implicitWriteDepth > 0)
        {
            ImplicitWriteBatch batch = ImplicitBatchForWrite();
            for (int index = 0; index < ordered.Length; index++)
            {
                batch.ValidateStage(
                    cache,
                    ordered[index].FieldId,
                    ordered[index].FixedOffset >= 0,
                    ordered[index].FixedOffset,
                    cache.OwnerRevision,
                    patches[index].ExpectedFieldRevision
                );
            }
            for (int index = 0; index < ordered.Length; index++)
            {
                batch.Stage(
                    cache,
                    ordered[index].FieldId,
                    ordered[index].FixedOffset >= 0,
                    ordered[index].FixedOffset,
                    cache.OwnerRevision,
                    patches[index].ExpectedFieldRevision,
                    values[index]
                );
            }
            if (stagedFixed is not null)
            {
                cache._pendingFixedBytes = stagedFixed;
                cache.InvalidateResolvedFixedReferences();
            }
            for (int index = 0; index < dynamicFields.Length; index++)
            {
                ScriptCachedDynamicField? field = dynamicFields[index];
                if (field is null)
                    continue;
                field.StagePending(values[index]);
                cache.InvalidateResolvedDynamicReferences(ordered[index].FieldId);
            }
            return;
        }

        if (stagedFixed is not null)
        {
            cache._pendingFixedBytes = stagedFixed;
            cache.InvalidateResolvedFixedReferences();
        }
        for (int index = 0; index < dynamicFields.Length; index++)
        {
            ScriptCachedDynamicField? field = dynamicFields[index];
            if (field is null)
                continue;
            field.StagePending(values[index]);
            cache.InvalidateResolvedDynamicReferences(ordered[index].FieldId);
        }

        try
        {
            cache.CommitPatches(patches, fixedFieldIds.ToArray());
        }
        catch
        {
            cache._pendingFixedBytes = null;
            foreach (ScriptCachedDynamicField? field in dynamicFields)
                field?.DiscardPending();
            throw;
        }
    }

    internal bool TryGetResolvedReference(
        uint fieldId,
        ScriptResolvedReferenceRole role,
        uint wireOffset,
        out ScriptResolvedReferenceValue? value,
        out ScriptOwnerCache resolvedCache
    )
    {
        resolvedCache =
            role == ScriptResolvedReferenceRole.Fixed
                ? EnsureFixed(resolveReferences: true)
                : EnsureDynamic(fieldId, resolveReferences: true);
        return resolvedCache._resolvedReferences.TryGetValue(
            new ScriptResolvedReferenceKey(fieldId, role, wireOffset),
            out value
        );
    }

    internal void UpdateGraphRevision(ulong graphRevision)
    {
        RequireActive();
        if (graphRevision == 0)
            throw new InvalidDataException("A committed graph revision cannot be zero.");
        GraphRevision = graphRevision;
    }

    internal void Poison(string reason)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(reason);
        _poisoned = true;
        _poisonReason = reason;
        ResetData();
    }

    private ScriptOwnerCache EnsureFixed(bool resolveReferences = false) => EnsureFixedCore(resolveReferences);

    private ScriptOwnerCache EnsureFixedCore(bool resolveReferences)
    {
        RequireActive();
        if (_fixedBlobs is not null)
            return EnsureFixedBlobMetadata(resolveReferences);
        if (_fixedFetched && (!resolveReferences || _resolvedFixedFetched))
            return this;
        ScriptFetchFlags flags = ScriptFetchFlags.Fixed;
        if (resolveReferences)
        {
            flags |= ScriptFetchFlags.ResolveReferences;
            if (_pendingFixedBytes is not null)
                flags |= ScriptFetchFlags.MetadataOnly;
        }
        return Fetch(ReadOnlySpan<uint>.Empty, flags, requireFixed: true);
    }

    private ScriptOwnerCache EnsureDynamic(uint fieldId, bool resolveReferences) =>
        EnsureDynamicCore(fieldId, resolveReferences);

    private ScriptOwnerCache EnsureDynamicCore(uint fieldId, bool resolveReferences)
    {
        RequireActive();
        bool hasField = _dynamicFields.ContainsKey(fieldId);
        if (hasField && (!resolveReferences || _resolvedDynamicFields.Contains(fieldId)))
            return this;
        Span<uint> fields = stackalloc uint[1];
        fields[0] = fieldId;
        ScriptFetchFlags flags = resolveReferences ? ScriptFetchFlags.ResolveReferences : ScriptFetchFlags.None;
        if (resolveReferences && hasField && _dynamicFields[fieldId].HasPending)
            flags |= ScriptFetchFlags.MetadataOnly;
        return Fetch(fields, flags, requireFixed: false);
    }

    internal ScriptOwnerCache PrepareReferenceOperationTarget()
    {
        if (t_implicitWriteBatch is null && !_evicted)
            return this;
        ScriptOwnerKey owner = Owner;
        ScriptPacketTransport transport = _transport;
        if (t_implicitWriteBatch is not null)
            FlushImplicitWriteBatchBoundary();
        return For(owner, transport);
    }

    private ScriptOwnerCache Fetch(
        ReadOnlySpan<uint> fieldIds,
        ScriptFetchFlags flags,
        bool requireFixed,
        bool allowUnchangedRetry = true
    )
    {
        bool allSelectedCached = fieldIds.Length != 0;
        foreach (uint fieldId in fieldIds)
            allSelectedCached &= _dynamicFields.ContainsKey(fieldId);
        ulong knownRevision =
            (flags & ScriptFetchFlags.ResolveReferences) != 0 ? 0
            : requireFixed && _fixedFetched || allSelectedCached ? OwnerRevision
            : 0;
        ScriptPacketRequest request = ScriptPacketRequests.Fetch(
            Owner,
            knownRevision,
            fieldIds,
            flags,
            NextRequestId()
        );
        ScriptPacketResponse response;
        try
        {
            response = _transport.Send(request);
        }
        catch (Exception error)
        {
            EvictAll();
            throw new ScriptDispatchFatalException(
                "Script owner FETCH response was not observable; all owner caches were evicted. "
                    + $"Cause: {error.Message}",
                error
            );
        }
        using ScriptPacketResponse ownedResponse = response;
        try
        {
            response.ThrowIfFailed("Script owner fetch");
        }
        catch (ScriptPacketException error)
        {
            HandleFailure(error);
            throw;
        }

        if ((response.Header.Flags & ScriptPacketFlags.Unchanged) != 0)
        {
            if (knownRevision == 0)
            {
                EvictAll();
                throw new ScriptDispatchFatalException(
                    "Script owner FETCH returned UNCHANGED without a known owner revision."
                );
            }
            ScriptOwnerCache target = ResolveResponseTarget(
                response.Header,
                ownMutation: false,
                ownMutationChanged: false,
                out bool reset
            );
            if (reset && allowUnchangedRetry)
                return target.Fetch(fieldIds, flags, requireFixed, allowUnchangedRetry: false);
            if (requireFixed && !target._fixedFetched || fieldIds.Length != 0 && !AllFieldsCached(target, fieldIds))
            {
                target.Poison("Native returned UNCHANGED without the requested managed cache rows.");
                throw new ScriptDispatchFatalException(
                    "Script owner fetch returned UNCHANGED for data absent from the managed cache."
                );
            }
            return target;
        }

        try
        {
            return InstallFetchResponse(response, fieldIds, flags, requireFixed);
        }
        catch (Exception error)
            when (error is InvalidDataException or OverflowException or ScriptDispatchFatalException)
        {
            EvictAll();
            if (error is ScriptDispatchFatalException)
                throw;
            throw new ScriptDispatchFatalException(
                "Script owner FETCH response violated the trusted packet contract.",
                error
            );
        }
    }

    private ScriptOwnerCache InstallFetchResponse(
        ScriptPacketResponse response,
        ReadOnlySpan<uint> requestedFieldIds,
        ScriptFetchFlags requestedFlags,
        bool requireFixed
    )
    {
        ReadOnlySpan<byte> packet = response.UsedBytes;
        bool metadataOnly = (requestedFlags & ScriptFetchFlags.MetadataOnly) != 0;
        ReadOnlySpan<byte> records = response.TopRecords(ScriptPacketWire.OwnerSnapshotSize);
        if (response.Header.RecordCount != 1)
            throw Malformed("FETCH response must contain exactly one owner snapshot.");
        ScriptOwnerSnapshot snapshot = ScriptPacketWire.ReadOwnerSnapshot(records);
        if (snapshot.Owner != Owner)
            throw Malformed("FETCH response owner does not match the requested OwnerKey.");
        if (snapshot.OwnerRevision == 0 || snapshot.FixedRevision == 0 || snapshot.GraphRevision == 0)
            throw Malformed("FETCH response contains a reserved zero revision.");
        if (snapshot.FixedLength > ScriptPacketWire.MaxFixedBlobBytes)
            throw Malformed("FETCH response fixed blob exceeds the ABI limit.");
        if (
            snapshot.DynamicCount > ScriptPacketWire.MaxPhaseEntries
            || snapshot.ReferenceCount > ScriptPacketWire.MaxPhaseEntries
        )
        {
            throw Malformed("FETCH response metadata count exceeds the ABI limit.");
        }

        ReadOnlySpan<byte> fixedBytesSpan = ScriptPacketWire.Slice(
            packet,
            snapshot.FixedOffset,
            snapshot.FixedLength,
            8,
            "fixed blob"
        );
        ReadOnlySpan<byte> dynamicBytes = ScriptPacketWire.SliceRecords(
            packet,
            snapshot.DynamicOffset,
            snapshot.DynamicCount,
            ScriptPacketWire.DynamicFieldSize,
            "dynamic fields"
        );
        ReadOnlySpan<byte> referenceBytes = ScriptPacketWire.SliceRecords(
            packet,
            snapshot.ReferencesOffset,
            snapshot.ReferenceCount,
            ScriptPacketWire.ResolvedReferenceSize,
            "resolved references"
        );
        string canonicalName = DecodeName(
            packet,
            snapshot.CanonicalNameOffset,
            snapshot.CanonicalNameLength,
            "owner canonical name"
        ) ?? throw Malformed("FETCH response omitted the canonical owner name.");

        if (!requireFixed && !fixedBytesSpan.IsEmpty)
        {
            throw Malformed("FETCH response returned an unrequested fixed blob.");
        }
        if (metadataOnly && (snapshot.FixedOffset != 0 || snapshot.FixedLength != 0))
            throw Malformed("METADATA_ONLY FETCH returned fixed data bytes.");

        uint previousFieldId = 0;
        var parsedDynamic = new List<(ScriptDynamicFieldRecord Record, byte[] Data)>(
            checked((int)snapshot.DynamicCount)
        );
        ulong ownerByteCount = snapshot.FixedLength;
        for (int index = 0; index < snapshot.DynamicCount; index++)
        {
            ScriptDynamicFieldRecord field = ScriptPacketWire.ReadDynamicField(
                dynamicBytes.Slice(index * ScriptPacketWire.DynamicFieldSize)
            );
            if (field.FieldId <= previousFieldId)
                throw Malformed("FETCH dynamic fields are not unique and ascending by field ID.");
            previousFieldId = field.FieldId;
            if (field.FieldRevision == 0)
                throw Malformed($"FETCH field {field.FieldId} contains reserved revision zero.");
            if (field.DataLength > ScriptPacketWire.MaxDynamicFieldBytes)
                throw Malformed($"FETCH field {field.FieldId} exceeds the dynamic-field ABI limit.");
            if (metadataOnly && (field.DataOffset != 0 || field.DataLength != 0))
            {
                throw Malformed($"METADATA_ONLY FETCH field {field.FieldId} returned a data range.");
            }
            byte[] data = ScriptPacketWire
                .Slice(packet, field.DataOffset, field.DataLength, 8, $"dynamic field {field.FieldId}")
                .ToArray();
            ownerByteCount = checked(ownerByteCount + field.DataLength);
            parsedDynamic.Add((field, data));
        }
        if (ownerByteCount > ScriptPacketWire.MaxOwnerBytes)
            throw Malformed("FETCH owner bytes exceed the aggregate owner ABI limit.");
        if (requestedFieldIds.Length != 0)
        {
            if (parsedDynamic.Count != requestedFieldIds.Length)
                throw Malformed("FETCH response dynamic field count does not exactly match its selection.");
            for (int index = 0; index < requestedFieldIds.Length; index++)
            {
                if (parsedDynamic[index].Record.FieldId != requestedFieldIds[index])
                    throw Malformed("FETCH response dynamic fields do not exactly match the selected IDs.");
            }
        }
        else if ((requestedFlags & ScriptFetchFlags.AllDynamic) == 0 && parsedDynamic.Count != 0)
        {
            throw Malformed("FETCH response returned unrequested dynamic fields.");
        }

        bool resolveReferences = (requestedFlags & ScriptFetchFlags.ResolveReferences) != 0;
        if (!resolveReferences && !referenceBytes.IsEmpty)
            throw Malformed("FETCH response returned unrequested resolved-reference metadata.");
        var parsedReferences = new Dictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue>();
        var parsedReferenceRecords = new List<ScriptResolvedReferenceRecord>(checked((int)snapshot.ReferenceCount));
        uint previousOccurrence = 0;
        for (int index = 0; index < snapshot.ReferenceCount; index++)
        {
            ScriptResolvedReferenceRecord record = ScriptPacketWire.ReadResolvedReference(
                referenceBytes.Slice(index * ScriptPacketWire.ResolvedReferenceSize)
            );
            if (record.OccurrenceId == 0 || record.OccurrenceId <= previousOccurrence)
                throw Malformed("Resolved references are not unique and ascending by occurrence ID.");
            previousOccurrence = record.OccurrenceId;
            if (requestedFieldIds.IsEmpty)
            {
                if (record.Role != ScriptResolvedReferenceRole.Fixed)
                    throw Malformed("Fixed FETCH returned a non-fixed resolved-reference role.");
            }
            else
            {
                if (
                    record.Role == ScriptResolvedReferenceRole.Fixed
                    || !ContainsSortedFieldId(requestedFieldIds, record.FieldId)
                )
                    throw Malformed("Dynamic FETCH returned a foreign resolved-reference role or field ID.");
            }
            string? typeName = DecodeName(
                packet,
                record.CanonicalNameOffset,
                record.CanonicalNameLength,
                $"resolved reference {record.OccurrenceId} canonical name"
            );
            ValidateResolvedReference(record, typeName);
            var key = new ScriptResolvedReferenceKey(record.FieldId, record.Role, record.WireOffset);
            if (!parsedReferences.TryAdd(key, new ScriptResolvedReferenceValue(record, typeName)))
                throw Malformed("Resolved-reference occurrence keys are not unique.");
            parsedReferenceRecords.Add(record);
        }

        ValidateFetchCanonicalRanges(packet, response.Header, snapshot, parsedDynamic, parsedReferenceRecords);

        byte[] fixedBytes = fixedBytesSpan.ToArray();
        ScriptOwnerCache target = ResolveResponseTarget(
            response.Header,
            ownMutation: false,
            ownMutationChanged: false,
            out bool reset
        );
        // A blob owner's fixed bytes stay in the blob, so a reset loses nothing staged.
        if (metadataOnly && !(requireFixed && _fixedBlobs is not null) && !ReferenceEquals(target, this))
        {
            throw new ScriptDispatchFatalException(
                "A metadata-only reference FETCH could not preserve staged managed field bytes after a cache reset."
            );
        }
        if (!reset && target.StorageEpoch != 0 && target.StorageEpoch == response.Header.StorageEpoch)
        {
            if (
                target.OwnerRevision != 0 && target.OwnerRevision != snapshot.OwnerRevision
                || target.FixedRevision != 0 && target.FixedRevision != snapshot.FixedRevision
                || target.GraphRevision != 0 && target.GraphRevision != snapshot.GraphRevision
            )
            {
                throw Malformed("Same-epoch FETCH changed an already-known owner revision.");
            }
            if (
                target.CanonicalOwnerName is not null
                && !string.Equals(target.CanonicalOwnerName, canonicalName, StringComparison.Ordinal)
            )
            {
                throw Malformed("Same-epoch FETCH changed the canonical owner name.");
            }
            if (
                requireFixed
                && !metadataOnly
                && target._fixedFetched
                && !target.RequireFixedBytes().AsSpan().SequenceEqual(fixedBytes)
            )
            {
                throw Malformed("Same-epoch FETCH changed cached fixed bytes.");
            }
            foreach ((ScriptDynamicFieldRecord record, byte[] data) in parsedDynamic)
            {
                if (
                    target._dynamicMetadata.TryGetValue(record.FieldId, out ScriptCachedDynamicMetadata known)
                    && (
                        known.Encoding != record.Encoding
                        || known.Flags != record.Flags
                        || known.Revision != record.FieldRevision
                    )
                )
                {
                    throw Malformed($"Same-epoch FETCH changed cached field {record.FieldId} metadata.");
                }
                if (
                    !metadataOnly
                    && target._dynamicFields.TryGetValue(record.FieldId, out ScriptCachedDynamicField? cached)
                    && !cached.Bytes.AsSpan().SequenceEqual(data)
                )
                {
                    throw Malformed($"Same-epoch FETCH changed cached field {record.FieldId} bytes.");
                }
            }
            if (resolveReferences)
            {
                if (
                    requestedFieldIds.IsEmpty
                    && target._resolvedFixedFetched
                    && !ResolvedScopeMatches(target._resolvedReferences, parsedReferences, static key =>
                        key.Role == ScriptResolvedReferenceRole.Fixed
                    )
                )
                {
                    throw Malformed("Same-epoch FETCH changed the cached fixed-reference resolution set.");
                }
                foreach (uint fieldId in requestedFieldIds)
                {
                    if (
                        target._resolvedDynamicFields.Contains(fieldId)
                        && !ResolvedScopeMatches(target._resolvedReferences, parsedReferences, key =>
                            key.FieldId == fieldId
                        )
                    )
                    {
                        throw Malformed($"Same-epoch FETCH changed cached field {fieldId} reference resolutions.");
                    }
                }
            }
        }
        if (requireFixed && !metadataOnly)
        {
            target._fixedBytes = fixedBytes;
            target._fixedFetched = true;
        }
        foreach ((ScriptDynamicFieldRecord record, byte[] data) in parsedDynamic)
        {
            var metadata = new ScriptCachedDynamicMetadata(record.Encoding, record.Flags, record.FieldRevision);
            target._dynamicMetadata[record.FieldId] = metadata;
            if (metadataOnly)
            {
                if (target._dynamicFields.TryGetValue(record.FieldId, out ScriptCachedDynamicField? cachedMetadata))
                {
                    cachedMetadata.InstallMetadata(record.Encoding, record.Flags, record.FieldRevision);
                }
                continue;
            }
            if (target._dynamicFields.TryGetValue(record.FieldId, out ScriptCachedDynamicField? cached))
                cached.Install(record.Encoding, record.Flags, record.FieldRevision, data);
            else
                target._dynamicFields.Add(
                    record.FieldId,
                    new ScriptCachedDynamicField(record.Encoding, record.Flags, record.FieldRevision, data)
                );
        }
        if (resolveReferences)
        {
            if (requestedFieldIds.IsEmpty)
            {
                target.RemoveResolvedReferencesForRole(ScriptResolvedReferenceRole.Fixed);
                target._resolvedFixedFetched = true;
            }
            else
            {
                foreach (uint fieldId in requestedFieldIds)
                {
                    target.RemoveResolvedReferencesForField(fieldId);
                    target._resolvedDynamicFields.Add(fieldId);
                }
            }
            foreach ((ScriptResolvedReferenceKey key, ScriptResolvedReferenceValue value) in parsedReferences)
                target._resolvedReferences.Add(key, value);
        }
        target.OwnerRevision = snapshot.OwnerRevision;
        target.FixedRevision = snapshot.FixedRevision;
        target.GraphRevision = snapshot.GraphRevision;
        target.StorageEpoch = response.Header.StorageEpoch;
        target.CanonicalOwnerName = canonicalName;
        return target;
    }
}
