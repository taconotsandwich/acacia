using System.Diagnostics.CodeAnalysis;

namespace Acacia.Engine;

internal sealed partial class ScriptOwnerCache
{

    private void CommitPatches(
        ReadOnlySpan<ScriptFieldPatch> patches,
        ReadOnlySpan<uint> fixedFieldIds,
        ulong? expectedOwnerRevision = null)
    {
        RequireActive();
        ulong requestedOwnerRevision = expectedOwnerRevision ?? OwnerRevision;
        ScriptPacketRequest request = ScriptPacketRequests.PatchNonReference(
            Owner,
            requestedOwnerRevision,
            patches,
            NextRequestId());
        ScriptPacketResponse response;
        try
        {
            response = _transport.Send(request);
        }
        catch (Exception error)
        {
            EvictAll();
            throw new ScriptDispatchFatalException(
                "Script owner PATCH outcome is ambiguous; all owner caches were evicted.",
                error);
        }
        using ScriptPacketResponse ownedResponse = response;
        try
        {
            response.ThrowIfFailed("Script owner patch");
        }
        catch (ScriptPacketException error)
        {
            HandleFailure(error);
            throw;
        }

        try
        {
            ReadOnlySpan<byte> records = response.TopRecords(ScriptPacketWire.OwnerRevisionSize);
            if (response.Header.RecordCount != 1)
                throw Malformed("PATCH response must contain exactly one owner revision record.");
            ScriptOwnerRevisionRecord revision = ScriptPacketWire.ReadOwnerRevision(records);
            if (revision.Owner != Owner || revision.OwnerRevision == 0 ||
                revision.FixedRevision == 0 || revision.GraphRevision == 0)
            {
                throw Malformed("PATCH response owner/revisions are not canonical.");
            }
            if (revision.PatchResultCount != patches.Length)
                throw Malformed("PATCH response result count does not match its request.");
            ReadOnlySpan<byte> resultBytes = ScriptPacketWire.SliceRecords(
                response.UsedBytes,
                revision.PatchResultsOffset,
                revision.PatchResultCount,
                ScriptPacketWire.PatchResultSize,
                "patch results");
            ValidatePatchCanonicalRanges(response, revision);

            var parsedResults = new ScriptPatchResultRecord[patches.Length];
            uint previous = 0;
            var fixedIds = fixedFieldIds.ToArray().ToHashSet();
            ulong? commonFixedRevision = null;
            bool patchChanged = false;
            for (int index = 0; index < revision.PatchResultCount; index++)
            {
                ScriptPatchResultRecord result = ScriptPacketWire.ReadPatchResult(
                    resultBytes.Slice(index * ScriptPacketWire.PatchResultSize));
                if (result.FieldId <= previous || result.FieldId != patches[index].FieldId ||
                    result.NewFieldRevision == 0)
                {
                    throw Malformed("PATCH results are not canonical or do not match the request.");
                }
                previous = result.FieldId;
                ulong expectedRevision = patches[index].ExpectedFieldRevision;
                if (result.NewFieldRevision != expectedRevision)
                {
                    if (expectedRevision == ulong.MaxValue ||
                        result.NewFieldRevision != expectedRevision + 1)
                    {
                        throw Malformed(
                            $"PATCH result {result.FieldId} did not preserve or advance its requested revision exactly once.");
                    }
                    patchChanged = true;
                }
                if (fixedIds.Contains(result.FieldId))
                {
                    commonFixedRevision ??= result.NewFieldRevision;
                    if (commonFixedRevision != result.NewFieldRevision)
                        throw Malformed("PATCH fixed-field results disagree on the common fixed revision.");
                }
                else if (!_dynamicFields.ContainsKey(result.FieldId))
                {
                    throw Malformed($"PATCH result names uncached dynamic field {result.FieldId}.");
                }
                parsedResults[index] = result;
            }
            if (commonFixedRevision is ulong fixedRevision && revision.FixedRevision != fixedRevision)
                throw Malformed("PATCH owner fixed revision disagrees with fixed-field results.");
            if (commonFixedRevision is not null && _pendingFixedBytes is null)
                throw Malformed("PATCH fixed-field response has no pending managed bytes.");
            ulong expectedResponseOwnerRevision = patchChanged
                ? requestedOwnerRevision == ulong.MaxValue
                    ? throw Malformed("PATCH owner revision cannot advance past ulong max.")
                    : requestedOwnerRevision + 1
                : requestedOwnerRevision;
            if (revision.OwnerRevision != expectedResponseOwnerRevision)
                throw Malformed("PATCH owner revision does not match its changed-field results.");
            if (commonFixedRevision is null && revision.FixedRevision != FixedRevision)
                throw Malformed("Dynamic-only PATCH changed the fixed revision.");
            if (revision.GraphRevision != GraphRevision)
                throw Malformed("Non-reference PATCH changed the graph revision.");

            ScriptOwnerCache target = ResolveResponseTarget(
                response.Header,
                ownMutation: true,
                ownMutationChanged: patchChanged,
                out _);
            if (!ReferenceEquals(target, this))
                return;
            foreach (ScriptPatchResultRecord result in parsedResults)
            {
                if (!fixedIds.Contains(result.FieldId))
                {
                    ScriptCachedDynamicField field = _dynamicFields[result.FieldId];
                    field.Commit(result.NewFieldRevision);
                    _dynamicMetadata[result.FieldId] = new ScriptCachedDynamicMetadata(
                        field.Encoding,
                        field.Flags,
                        field.Revision);
                }
            }
            if (commonFixedRevision is not null)
            {
                _fixedBytes = _pendingFixedBytes!;
                _pendingFixedBytes = null;
            }
            OwnerRevision = revision.OwnerRevision;
            FixedRevision = revision.FixedRevision;
            GraphRevision = revision.GraphRevision;
            StorageEpoch = response.Header.StorageEpoch;
        }
        catch (Exception error) when (
            error is InvalidDataException or OverflowException or ScriptDispatchFatalException)
        {
            EvictAll();
            if (error is ScriptDispatchFatalException)
                throw;
            throw new ScriptDispatchFatalException(
                "Script owner PATCH committed but its response could not be reconciled.",
                error);
        }
    }

    private static ImplicitWriteBatch ImplicitBatchForWrite()
        => t_implicitWriteBatch ??= new ImplicitWriteBatch();

    // An implicit write equal to this cache's reads and to the batch's staged value changes
    // nothing, so it is skipped; it still validates so it throws wherever staging would.
    private bool IsUnchangedImplicitWrite(uint fieldId, int fixedOffset, ReadOnlySpan<byte> value)
    {
        bool isFixed = fixedOffset >= 0;
        ReadOnlySpan<byte> current;
        ulong expectedFieldRevision;
        if (isFixed)
        {
            current = RequireFixedBytes().AsSpan(fixedOffset, value.Length);
            expectedFieldRevision = FixedRevision;
        }
        else
        {
            ScriptCachedDynamicField field = _dynamicFields[fieldId];
            current = field.Bytes;
            expectedFieldRevision = field.Revision;
        }
        if (!value.SequenceEqual(current))
            return false;
        ImplicitWriteBatch? batch = t_implicitWriteBatch;
        if (batch is null)
        {
            ImplicitWriteBatch.ValidateStageArguments(
                isFixed,
                fixedOffset,
                OwnerRevision,
                expectedFieldRevision);
            return true;
        }
        // After a boundary reset the staged value lives only in the batch.
        if (batch.TryGetStagedValue(Owner, fieldId, out byte[]? staged) &&
            !value.SequenceEqual(staged))
        {
            return false;
        }
        batch.ValidateStage(
            this,
            fieldId,
            isFixed,
            fixedOffset,
            OwnerRevision,
            expectedFieldRevision);
        return true;
    }

    private void CommitImplicitWrites(ImplicitOwnerWriteSet ownerWrites)
    {
        if (ownerWrites.Writes.Count == 0)
            return;
        ScriptOwnerCache target = this;
        try
        {
            ImplicitFieldWrite[] ordered = ownerWrites.Writes.Values
                .OrderBy(static write => write.FieldId)
                .ToArray();
            target = For(ownerWrites.Owner, ownerWrites.Transport);
            ownerWrites.TrackCache(target);
            if (!ReferenceEquals(target, ownerWrites.InitialCache))
            {
                target = target.EnsureImplicitWriteData(ordered, ownerWrites);
                ownerWrites.TrackCache(target);
                target.StageImplicitWrites(ordered);
            }
            var patches = new ScriptFieldPatch[ordered.Length];
            var fixedFieldIds = new List<uint>();
            for (int index = 0; index < ordered.Length; index++)
            {
                ImplicitFieldWrite write = ordered[index];
                if (write.Fixed)
                    fixedFieldIds.Add(write.FieldId);
                patches[index] = new ScriptFieldPatch(
                    write.FieldId,
                    write.ExpectedFieldRevision,
                    ScriptMutationPatchFlags.None,
                    write.Value);
            }
            target.CommitPatches(
                patches,
                fixedFieldIds.ToArray(),
                ownerWrites.ExpectedOwnerRevision);
        }
        catch
        {
            ownerWrites.TrackCache(target);
            ownerWrites.DiscardAll();
            throw;
        }
    }

    private ScriptOwnerCache EnsureImplicitWriteData(
        IReadOnlyList<ImplicitFieldWrite> writes,
        ImplicitOwnerWriteSet ownerWrites)
    {
        RequireActive();
        uint[] missingDynamicFieldIds = writes
            .Where(write => !write.Fixed && !_dynamicFields.ContainsKey(write.FieldId))
            .Select(static write => write.FieldId)
            .ToArray();
        bool requireFixed = writes.Any(static write => write.Fixed) && !_fixedFetched;
        if (missingDynamicFieldIds.Length == 0 && !requireFixed)
            return this;

        ScriptOwnerCache target = Fetch(
            missingDynamicFieldIds,
            requireFixed ? ScriptFetchFlags.Fixed : ScriptFetchFlags.None,
            requireFixed);
        ownerWrites.TrackCache(target);
        if (target.HasAllImplicitWriteData(writes))
            return target;

        uint[] requiredDynamicFieldIds = writes
            .Where(static write => !write.Fixed)
            .Select(static write => write.FieldId)
            .ToArray();
        bool requiresFixed = writes.Any(static write => write.Fixed);
        target = target.Fetch(
            requiredDynamicFieldIds,
            requiresFixed ? ScriptFetchFlags.Fixed : ScriptFetchFlags.None,
            requiresFixed);
        ownerWrites.TrackCache(target);
        if (!target.HasAllImplicitWriteData(writes))
        {
            throw new ScriptDispatchFatalException(
                "Script owner rehydration did not restore all staged implicit-write fields.");
        }
        return target;
    }

    private bool HasAllImplicitWriteData(IReadOnlyList<ImplicitFieldWrite> writes)
    {
        if (writes.Any(static write => write.Fixed) && !_fixedFetched)
            return false;
        return writes.All(write => write.Fixed || _dynamicFields.ContainsKey(write.FieldId));
    }

    private void StageImplicitWrites(IReadOnlyList<ImplicitFieldWrite> writes)
    {
        byte[]? stagedFixed = null;
        foreach (ImplicitFieldWrite write in writes)
        {
            if (write.Fixed)
            {
                if (write.FixedOffset < 0)
                    throw new InvalidOperationException("An implicit fixed write has no blob offset.");
                stagedFixed ??= RequireCommittedFixedBytes().ToArray();
                ValidateFixedRange(
                    stagedFixed.Length,
                    write.FixedOffset,
                    write.Value.Length,
                    write.FieldId);
                write.Value.CopyTo(stagedFixed, write.FixedOffset);
            }
            else
            {
                _dynamicFields[write.FieldId].StagePending(write.Value);
            }
        }
        if (stagedFixed is not null)
            _pendingFixedBytes = stagedFixed;
    }

    private void DiscardImplicitWrites(IReadOnlyDictionary<uint, ImplicitFieldWrite> writes)
    {
        _pendingFixedBytes = null;
        foreach (ImplicitFieldWrite write in writes.Values)
        {
            if (!write.Fixed && _dynamicFields.TryGetValue(
                    write.FieldId,
                    out ScriptCachedDynamicField? field))
            {
                field.DiscardPending();
            }
        }
    }

    private readonly record struct ImplicitFieldWrite(
        uint FieldId,
        bool Fixed,
        int FixedOffset,
        ulong ExpectedFieldRevision,
        byte[] Value);

    private sealed class ImplicitOwnerWriteSet
    {
        private List<ScriptOwnerCache>? _replacementCaches;

        internal ImplicitOwnerWriteSet(
            ScriptOwnerCache initialCache,
            ulong expectedOwnerRevision)
        {
            InitialCache = initialCache;
            Owner = initialCache.Owner;
            Transport = initialCache._transport;
            ExpectedOwnerRevision = expectedOwnerRevision;
        }

        internal ScriptOwnerCache InitialCache { get; }

        internal ScriptOwnerKey Owner { get; }

        internal ScriptPacketTransport Transport { get; }

        internal ulong ExpectedOwnerRevision { get; }

        internal Dictionary<uint, ImplicitFieldWrite> Writes { get; } = new();

        internal void Stage(
            ScriptOwnerCache cache,
            uint fieldId,
            bool isFixed,
            int fixedOffset,
            ulong expectedOwnerRevision,
            ulong expectedFieldRevision,
            byte[] value)
        {
            ValidateStage(
                cache,
                fieldId,
                isFixed,
                fixedOffset,
                expectedOwnerRevision,
                expectedFieldRevision);
            TrackCache(cache);
            if (Writes.TryGetValue(fieldId, out ImplicitFieldWrite existing))
            {
                Writes[fieldId] = existing with { Value = value };
                return;
            }
            Writes.Add(
                fieldId,
                new ImplicitFieldWrite(
                    fieldId,
                    isFixed,
                    fixedOffset,
                    expectedFieldRevision,
                    value));
        }

        internal void ValidateStage(
            ScriptOwnerCache cache,
            uint fieldId,
            bool isFixed,
            int fixedOffset,
            ulong expectedOwnerRevision,
            ulong expectedFieldRevision)
        {
            if (!ReferenceEquals(cache._transport, Transport))
            {
                throw new InvalidOperationException(
                    "Implicit writes for one owner disagree on their packet transport.");
            }
            if (expectedOwnerRevision != ExpectedOwnerRevision)
            {
                throw new InvalidOperationException(
                    "Implicit writes for one owner disagree on their expected owner revision.");
            }
            if (Writes.TryGetValue(fieldId, out ImplicitFieldWrite existing))
            {
                if (existing.Fixed != isFixed ||
                    existing.FixedOffset != fixedOffset ||
                    existing.ExpectedFieldRevision != expectedFieldRevision)
                {
                    throw new InvalidOperationException(
                        $"Implicit field {fieldId} was restaged with incompatible write metadata.");
                }
            }
        }

        internal void TrackCache(ScriptOwnerCache cache)
        {
            if (ReferenceEquals(cache, InitialCache))
                return;
            _replacementCaches ??= new List<ScriptOwnerCache>();
            if (!_replacementCaches.Any(observed => ReferenceEquals(observed, cache)))
                _replacementCaches.Add(cache);
        }

        internal void DiscardAll()
        {
            InitialCache.DiscardImplicitWrites(Writes);
            if (_replacementCaches is null)
                return;
            foreach (ScriptOwnerCache cache in _replacementCaches)
                cache.DiscardImplicitWrites(Writes);
        }
    }

    private sealed class ImplicitWriteBatch
    {
        private Dictionary<ScriptOwnerKey, ImplicitOwnerWriteSet>? _writes;
        private List<ScriptOwnerKey>? _owners;

        internal void Stage(
            ScriptOwnerCache cache,
            uint fieldId,
            bool isFixed,
            int fixedOffset,
            ulong expectedOwnerRevision,
            ulong expectedFieldRevision,
            byte[] value)
        {
            ValidateStageArguments(
                isFixed,
                fixedOffset,
                expectedOwnerRevision,
                expectedFieldRevision);
            _writes ??= new Dictionary<ScriptOwnerKey, ImplicitOwnerWriteSet>();
            _owners ??= new List<ScriptOwnerKey>();
            if (!_writes.TryGetValue(cache.Owner, out ImplicitOwnerWriteSet? ownerWrites))
            {
                ownerWrites = new ImplicitOwnerWriteSet(cache, expectedOwnerRevision);
                _writes.Add(cache.Owner, ownerWrites);
                _owners.Add(cache.Owner);
            }
            ownerWrites.Stage(
                cache,
                fieldId,
                isFixed,
                fixedOffset,
                expectedOwnerRevision,
                expectedFieldRevision,
                value);
        }

        internal void ValidateStage(
            ScriptOwnerCache cache,
            uint fieldId,
            bool isFixed,
            int fixedOffset,
            ulong expectedOwnerRevision,
            ulong expectedFieldRevision)
        {
            ValidateStageArguments(
                isFixed,
                fixedOffset,
                expectedOwnerRevision,
                expectedFieldRevision);
            if (_writes is not null &&
                _writes.TryGetValue(cache.Owner, out ImplicitOwnerWriteSet? ownerWrites))
            {
                ownerWrites.ValidateStage(
                    cache,
                    fieldId,
                    isFixed,
                    fixedOffset,
                    expectedOwnerRevision,
                    expectedFieldRevision);
            }
        }

        internal bool TryGetStagedValue(
            ScriptOwnerKey owner,
            uint fieldId,
            [NotNullWhen(true)] out byte[]? value)
        {
            if (_writes is not null &&
                _writes.TryGetValue(owner, out ImplicitOwnerWriteSet? ownerWrites) &&
                ownerWrites.Writes.TryGetValue(fieldId, out ImplicitFieldWrite write))
            {
                value = write.Value;
                return true;
            }
            value = null;
            return false;
        }

        internal static void ValidateStageArguments(
            bool isFixed,
            int fixedOffset,
            ulong expectedOwnerRevision,
            ulong expectedFieldRevision)
        {
            if (isFixed != (fixedOffset >= 0))
                throw new ArgumentOutOfRangeException(nameof(fixedOffset));
            if (expectedOwnerRevision == 0)
                throw new ArgumentOutOfRangeException(nameof(expectedOwnerRevision));
            if (expectedFieldRevision == 0)
                throw new ArgumentOutOfRangeException(nameof(expectedFieldRevision));
        }

        internal void CommitAll()
        {
            if (_owners is null || _writes is null)
                return;
            int committed = 0;
            try
            {
                for (; committed < _owners.Count; committed++)
                {
                    ScriptOwnerKey owner = _owners[committed];
                    ImplicitOwnerWriteSet ownerWrites = _writes[owner];
                    _writes.Remove(owner);
                    ownerWrites.InitialCache.CommitImplicitWrites(ownerWrites);
                }
                _owners.Clear();
            }
            catch
            {
                for (int index = committed + 1; index < _owners.Count; index++)
                {
                    ScriptOwnerKey owner = _owners[index];
                    if (_writes.TryGetValue(
                            owner,
                            out ImplicitOwnerWriteSet? ownerWrites))
                    {
                        ownerWrites.DiscardAll();
                    }
                }
                _owners.Clear();
                _writes.Clear();
                throw;
            }
            _owners.Clear();
            _writes.Clear();
        }

        internal void DiscardAll()
        {
            if (_owners is null || _writes is null)
                return;
            foreach (ImplicitOwnerWriteSet ownerWrites in _writes.Values)
                ownerWrites.DiscardAll();
            _owners.Clear();
            _writes.Clear();
        }
    }
}
