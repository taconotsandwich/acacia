using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

internal sealed partial class ScriptOwnerCache
{
    private static readonly object RegistryGate = new();
    private static readonly Dictionary<ScriptOwnerKey, ScriptOwnerCache> Registry = new();
    private static readonly Dictionary<ulong, HashSet<ScriptOwnerKey>> RegistryByEntity = new();
    private static long _requestId;
    private static ulong _storageEpoch;

    [ThreadStatic]
    private static ImplicitWriteBatch? _implicitWriteBatch;

    [ThreadStatic]
    private static int _implicitWriteDepth;

    [ThreadStatic]
    private static List<ScriptOwnerCache>? _deferredEvictions;

    private readonly ScriptPacketTransport _transport;
    private readonly Dictionary<uint, ScriptCachedDynamicField> _dynamicFields = new();
    private readonly Dictionary<uint, ScriptCachedDynamicMetadata> _dynamicMetadata = new();
    private readonly Dictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue> _resolvedReferences = new();
    private readonly HashSet<uint> _resolvedDynamicFields = new();
    private byte[]? _fixedBytes;
    private byte[]? _pendingFixedBytes;
    private bool _fixedFetched;
    private bool _resolvedFixedFetched;
    private bool _evicted;
    private bool _poisoned;
    private string? _poisonReason;

    private ScriptOwnerCache(ScriptOwnerKey owner, ScriptPacketTransport transport)
    {
        Owner = owner;
        _transport = transport;
        _fixedBlobs = owner.Kind == ScriptOwnerKind.Script ? transport.FixedBlobs : null;
    }

    internal ScriptOwnerKey Owner { get; }

    internal ScriptPacketTransport Transport => _transport;

    internal ulong OwnerRevision { get; private set; }

    internal ulong FixedRevision { get; private set; }

    internal ulong GraphRevision { get; private set; }

    internal ulong StorageEpoch { get; private set; }

    internal string? CanonicalOwnerName { get; private set; }

    internal static ScriptOwnerCache For(ScriptOwnerKey owner, ScriptPacketTransport? transport = null)
    {
        owner.Validate();
        lock (RegistryGate)
        {
            if (Registry.TryGetValue(owner, out ScriptOwnerCache? cache) && !cache._evicted)
            {
                if (transport is null || ReferenceEquals(cache._transport, transport))
                    return cache;
                cache.MarkEvicted();
            }
            cache = new ScriptOwnerCache(owner, transport ?? ScriptPacketTransport.Shared);
            Registry[owner] = cache;
            IndexOwnerLocked(owner);
            return cache;
        }
    }

    internal bool IsReusableFor(ScriptOwnerKey owner) => !_evicted && Owner == owner;

    internal static void BeginImplicitWriteBatch()
    {
        _implicitWriteDepth++;
    }

    internal static void FlushImplicitWriteBatchBoundary()
    {
        if (_implicitWriteDepth == 0)
            return;
        ImplicitWriteBatch? batch = _implicitWriteBatch;
        _implicitWriteBatch = null;
        CommitImplicitWrites(batch);
    }

    internal static void EndImplicitWriteBatch()
    {
        if (_implicitWriteDepth == 0)
            return;
        if (_implicitWriteDepth == 1)
            StageForeignReferenceChanges();
        _implicitWriteDepth--;
        if (_implicitWriteDepth > 0)
            return;
        ImplicitWriteBatch? batch = _implicitWriteBatch;
        _implicitWriteBatch = null;
        try
        {
            CommitImplicitWrites(batch);
        }
        finally
        {
            FlushDeferredEvictions();
        }
    }

    // The staged packet writes commit first; when they fail, the in-place blob
    // writes of the same scope are put back too.
    private static void CommitImplicitWrites(ImplicitWriteBatch? batch)
    {
        try
        {
            batch?.CommitAll();
        }
        catch
        {
            RestoreFixedBlobWrites();
            throw;
        }
        CommitFixedBlobWrites();
    }

    /// <summary>
    /// Stages the changes scripts made to reference objects from other assemblies with the
    /// callback's woven writes, which a save reads once they commit, and copies into those
    /// objects the changes made to their storage from outside. A failed copy discards the
    /// batch, as a failed callback does.
    /// </summary>
    private static void StageForeignReferenceChanges()
    {
        try
        {
            ScriptReferenceRuntime.SyncAttachedForeignReferences();
        }
        catch (Exception)
        {
            DiscardImplicitWriteBatch();
            throw;
        }
    }

    internal static void DiscardImplicitWriteBatch()
    {
        ImplicitWriteBatch? batch = _implicitWriteBatch;
        _implicitWriteBatch = null;
        _implicitWriteDepth = 0;
        try
        {
            RestoreFixedBlobWrites();
        }
        finally
        {
            try
            {
                batch?.DiscardAll();
            }
            finally
            {
                FlushDeferredEvictions();
            }
        }
    }

    internal static bool ImplicitWriteBatchAllocatedForTests => _implicitWriteBatch is not null;

    internal static void DeferEviction(ScriptOwnerCache cache)
    {
        ArgumentNullException.ThrowIfNull(cache);
        if (_implicitWriteDepth == 0)
        {
            EvictExact(cache);
            return;
        }
        (_deferredEvictions ??= new List<ScriptOwnerCache>()).Add(cache);
    }

    private static void FlushDeferredEvictions()
    {
        List<ScriptOwnerCache>? caches = _deferredEvictions;
        _deferredEvictions = null;
        if (caches is null)
            return;
        foreach (ScriptOwnerCache cache in caches)
            EvictExact(cache);
    }

    private static void EvictExact(ScriptOwnerCache cache)
    {
        lock (RegistryGate)
        {
            if (
                Registry.TryGetValue(cache.Owner, out ScriptOwnerCache? registered)
                && ReferenceEquals(registered, cache)
            )
            {
                Registry.Remove(cache.Owner);
                UnindexOwnerLocked(cache.Owner);
            }
            cache.MarkEvicted();
        }
    }

    internal static void Evict(ScriptOwnerKey owner)
    {
        lock (RegistryGate)
        {
            if (Registry.Remove(owner, out ScriptOwnerCache? cache))
            {
                UnindexOwnerLocked(owner);
                cache.MarkEvicted();
            }
        }
    }

    internal static void EvictEntity(ulong entityBits)
    {
        if (entityBits == 0)
            return;
        lock (RegistryGate)
        {
            if (!RegistryByEntity.Remove(entityBits, out HashSet<ScriptOwnerKey>? owners))
                return;
            foreach (ScriptOwnerKey owner in owners)
            {
                if (Registry.Remove(owner, out ScriptOwnerCache? cache))
                    cache.MarkEvicted();
            }
        }
    }

    internal static void EvictAll() => EvictAll(resetStorageEpoch: true);

    internal static void EvictAllPreservingStorageEpoch() => EvictAll(resetStorageEpoch: false);

    private static void EvictAll(bool resetStorageEpoch)
    {
        lock (RegistryGate)
            EvictAllLocked(resetStorageEpoch);
    }

    private static void EvictAllLocked(bool resetStorageEpoch)
    {
        foreach (ScriptOwnerCache cache in Registry.Values)
            cache.MarkEvicted();
        Registry.Clear();
        RegistryByEntity.Clear();
        if (resetStorageEpoch)
            _storageEpoch = 0;
    }

    internal static void ObserveStorageEpoch(ulong storageEpoch, bool reset, bool requireAdvance = false)
    {
        if (storageEpoch == 0)
        {
            EvictAll();
            throw new ScriptDispatchFatalException("A successful script packet response returned storage epoch zero.");
        }
        lock (RegistryGate)
        {
            if (_storageEpoch != 0)
            {
                if (storageEpoch < _storageEpoch)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException("Observed script storage epoch regressed.");
                }
                if (requireAdvance && storageEpoch == _storageEpoch)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException(
                        "A successful script storage mutation did not advance storage epoch."
                    );
                }
                reset |= storageEpoch != _storageEpoch;
            }
            if (reset)
            {
                foreach (ScriptOwnerCache cache in Registry.Values)
                    cache.MarkEvicted();
                Registry.Clear();
                RegistryByEntity.Clear();
            }
            _storageEpoch = storageEpoch;
        }
    }

    internal static void ObserveReferenceHandleInstallation(
        ScriptOwnerCache source,
        ulong storageEpoch,
        ulong expectedGraphRevision,
        ulong graphRevision
    )
    {
        ArgumentNullException.ThrowIfNull(source);
        if (
            storageEpoch == 0
            || expectedGraphRevision == 0
            || expectedGraphRevision == ulong.MaxValue
            || graphRevision != expectedGraphRevision + 1
        )
        {
            EvictAll();
            throw new ScriptDispatchFatalException(
                "A successful reference-handle installation returned non-canonical revisions."
            );
        }
        lock (RegistryGate)
        {
            source.RequireActive();
            if (
                !Registry.TryGetValue(source.Owner, out ScriptOwnerCache? registered)
                || !ReferenceEquals(source, registered)
            )
            {
                EvictAllLocked(resetStorageEpoch: true);
                throw new ScriptDispatchFatalException("The reference-handle source cache is no longer authoritative.");
            }
            if (
                source.GraphRevision != expectedGraphRevision
                || Registry.Values.Any(cache =>
                    cache.Owner.EntityBits == source.Owner.EntityBits
                    && cache.GraphRevision != 0
                    && cache.GraphRevision != expectedGraphRevision
                )
            )
            {
                EvictAllLocked(resetStorageEpoch: true);
                throw new ScriptDispatchFatalException(
                    "Reference-handle installation observed divergent entity graph revisions."
                );
            }
            if (_storageEpoch != 0)
            {
                if (storageEpoch <= _storageEpoch)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException(
                        "A reference-handle installation did not advance the storage epoch."
                    );
                }
                if (storageEpoch - _storageEpoch != 1)
                {
                    EvictAllLocked(resetStorageEpoch: false);
                    _storageEpoch = storageEpoch;
                    return;
                }
            }

            foreach (ScriptOwnerCache cache in Registry.Values)
            {
                cache.StorageEpoch = storageEpoch;
                if (cache.Owner.EntityBits != source.Owner.EntityBits)
                    continue;
                cache.GraphRevision = graphRevision;
                cache.InvalidateResolvedReferences();
            }
            _storageEpoch = storageEpoch;
        }
    }

    internal ScriptCachedDynamicField DynamicField(uint fieldId)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ScriptOwnerCache cache = EnsureDynamic(fieldId, resolveReferences: false);
        return cache._dynamicFields[fieldId];
    }

    internal ScriptCachedDynamicField DynamicReferenceField(uint fieldId)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ScriptOwnerCache cache = EnsureDynamic(fieldId, resolveReferences: true);
        return cache._dynamicFields[fieldId];
    }

    internal void WriteDynamic(uint fieldId, ReadOnlySpan<byte> value)
    {
        ScriptOwnerCache cache = EnsureDynamic(fieldId, resolveReferences: false);
        ScriptCachedDynamicField field = cache._dynamicFields[fieldId];
        if (_implicitWriteDepth > 0 && cache.IsUnchangedImplicitWrite(fieldId, -1, value))
        {
            field.Restamp();
            return;
        }
        byte[] staged = value.ToArray();
        if (_implicitWriteDepth > 0)
        {
            ImplicitBatchForWrite()
                .Stage(
                    cache,
                    fieldId,
                    isFixed: false,
                    fixedOffset: -1,
                    expectedOwnerRevision: cache.OwnerRevision,
                    expectedFieldRevision: field.Revision,
                    value: staged
                );
            field.StagePending(staged);
            cache.InvalidateResolvedDynamicReferences(fieldId);
            return;
        }
        field.StagePending(staged);
        cache.InvalidateResolvedDynamicReferences(fieldId);
        try
        {
            cache.CommitPatches(
                [new ScriptFieldPatch(fieldId, field.Revision, ScriptMutationPatchFlags.None, staged)],
                fixedFieldIds: ReadOnlySpan<uint>.Empty
            );
        }
        catch
        {
            field.DiscardPending();
            throw;
        }
    }
}
