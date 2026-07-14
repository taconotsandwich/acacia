using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

namespace Acacia.Engine;

internal readonly record struct ScriptResolvedReferenceKey(
    uint FieldId,
    ScriptResolvedReferenceRole Role,
    uint WireOffset);

internal readonly record struct ScriptBatchFieldWrite(
    uint FieldId,
    int FixedOffset,
    ReadOnlyMemory<byte> Value);

internal sealed record ScriptResolvedReferenceValue(
    ScriptResolvedReferenceRecord Record,
    string? CanonicalTypeName);

internal readonly record struct ScriptCachedDynamicMetadata(
    ScriptDynamicEncoding Encoding,
    ScriptDynamicFieldFlags Flags,
    ulong Revision);

internal sealed class ScriptCachedDynamicField
{
    private object? _parsedIdentity;
    private object? _parsedValue;
    private ulong _managedVersion;
    private byte[] _bytes;
    private byte[]? _pendingBytes;
    private ulong _pendingVersionBefore;
    private ScriptDynamicFieldFlags _pendingFlagsBefore;

    internal ScriptCachedDynamicField(
        ScriptDynamicEncoding encoding,
        ScriptDynamicFieldFlags flags,
        ulong revision,
        byte[] bytes)
    {
        Encoding = encoding;
        Flags = flags;
        Revision = revision;
        _bytes = bytes;
        _managedVersion = revision;
    }

    internal ScriptDynamicEncoding Encoding { get; private set; }

    internal ScriptDynamicFieldFlags Flags { get; private set; }

    internal ulong Revision { get; private set; }

    internal byte[] Bytes => _pendingBytes ?? _bytes;

    internal ulong ManagedVersion => _managedVersion;

    internal bool HasPending => _pendingBytes is not null;

    internal T GetOrCreateParsed<T>(object identity, Func<ReadOnlyMemory<byte>, T> parser)
    {
        ArgumentNullException.ThrowIfNull(identity);
        ArgumentNullException.ThrowIfNull(parser);
        if (ReferenceEquals(_parsedIdentity, identity) && _parsedValue is T parsed)
            return parsed;
        T created = parser(Bytes);
        _parsedIdentity = identity;
        _parsedValue = created;
        return created;
    }

    internal void StagePending(byte[] bytes)
    {
        ArgumentNullException.ThrowIfNull(bytes);
        if (_pendingBytes is null)
        {
            _pendingVersionBefore = _managedVersion;
            _pendingFlagsBefore = Flags;
        }
        _pendingBytes = bytes;
        if (Encoding != ScriptDynamicEncoding.Opaque)
        {
            bool encodedNull = bytes.Length >= sizeof(int) &&
                System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(bytes) == -1;
            Flags = encodedNull
                ? Flags | ScriptDynamicFieldFlags.IsNull
                : Flags & ~ScriptDynamicFieldFlags.IsNull;
        }
        _parsedIdentity = null;
        _parsedValue = null;
        BumpManagedVersion();
    }

    internal void DiscardPending()
    {
        if (_pendingBytes is null)
            return;
        _pendingBytes = null;
        Flags = _pendingFlagsBefore;
        _managedVersion = _pendingVersionBefore;
        _pendingVersionBefore = 0;
        _pendingFlagsBefore = ScriptDynamicFieldFlags.None;
        _parsedIdentity = null;
        _parsedValue = null;
    }

    internal void Install(
        ScriptDynamicEncoding encoding,
        ScriptDynamicFieldFlags flags,
        ulong revision,
        byte[] bytes)
    {
        Encoding = encoding;
        Flags = flags;
        Revision = revision;
        _bytes = bytes;
        _pendingBytes = null;
        _pendingVersionBefore = 0;
        _pendingFlagsBefore = ScriptDynamicFieldFlags.None;
        _parsedIdentity = null;
        _parsedValue = null;
        BumpManagedVersion(revision);
    }

    internal void InstallMetadata(
        ScriptDynamicEncoding encoding,
        ScriptDynamicFieldFlags flags,
        ulong revision)
    {
        Encoding = encoding;
        Revision = revision;
        if (_pendingBytes is null)
            Flags = flags;
        else
            _pendingFlagsBefore = flags;
        if (_managedVersion < revision)
            _managedVersion = revision;
    }

    internal void Commit(ulong revision)
    {
        if (_pendingBytes is not null)
        {
            _bytes = _pendingBytes;
            _pendingBytes = null;
            _pendingVersionBefore = 0;
            _pendingFlagsBefore = ScriptDynamicFieldFlags.None;
        }
        Revision = revision;
        if (_managedVersion == 0)
            _managedVersion = revision == 0 ? 1 : revision;
    }

    private void BumpManagedVersion(ulong floor = 0)
    {
        _managedVersion = unchecked(_managedVersion + 1);
        if (_managedVersion == 0 || _managedVersion < floor)
            _managedVersion = floor == 0 ? 1 : floor;
    }
}

internal sealed class ScriptOwnerCache
{
    private static readonly object RegistryGate = new();
    private static readonly Dictionary<ScriptOwnerKey, ScriptOwnerCache> Registry = new();
    private static readonly Dictionary<ulong, HashSet<ScriptOwnerKey>> RegistryByEntity = new();
    private static readonly UTF8Encoding StrictUtf8 = new(false, true);
    private static long s_requestId;
    private static ulong s_storageEpoch;
    [ThreadStatic]
    private static ImplicitWriteBatch? t_implicitWriteBatch;
    [ThreadStatic]
    private static int t_implicitWriteDepth;
    [ThreadStatic]
    private static List<ScriptOwnerCache>? t_deferredEvictions;

    private readonly ScriptPacketTransport _transport;
    private readonly Dictionary<uint, ScriptCachedDynamicField> _dynamicFields = new();
    private readonly Dictionary<uint, ScriptCachedDynamicMetadata> _dynamicMetadata = new();
    private readonly Dictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue>
        _resolvedReferences = new();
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
    }

    internal ScriptOwnerKey Owner { get; }

    internal ScriptPacketTransport Transport => _transport;

    internal ulong OwnerRevision { get; private set; }

    internal ulong FixedRevision { get; private set; }

    internal ulong GraphRevision { get; private set; }

    internal ulong StorageEpoch { get; private set; }

    internal string? CanonicalOwnerName { get; private set; }

    internal static ScriptOwnerCache For(
        ScriptOwnerKey owner,
        ScriptPacketTransport? transport = null)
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
        t_implicitWriteDepth++;
    }

    internal static void FlushImplicitWriteBatchBoundary()
    {
        if (t_implicitWriteDepth == 0)
            return;
        ImplicitWriteBatch? batch = t_implicitWriteBatch;
        t_implicitWriteBatch = null;
        batch?.CommitAll();
    }

    internal static void EndImplicitWriteBatch()
    {
        if (t_implicitWriteDepth == 0)
            return;
        t_implicitWriteDepth--;
        if (t_implicitWriteDepth > 0)
            return;
        ImplicitWriteBatch? batch = t_implicitWriteBatch;
        t_implicitWriteBatch = null;
        try
        {
            batch?.CommitAll();
        }
        finally
        {
            FlushDeferredEvictions();
        }
    }

    internal static void DiscardImplicitWriteBatch()
    {
        ImplicitWriteBatch? batch = t_implicitWriteBatch;
        t_implicitWriteBatch = null;
        t_implicitWriteDepth = 0;
        try
        {
            batch?.DiscardAll();
        }
        finally
        {
            FlushDeferredEvictions();
        }
    }

    internal static bool ImplicitWriteBatchAllocatedForTests =>
        t_implicitWriteBatch is not null;

    internal static void DeferEviction(ScriptOwnerCache cache)
    {
        ArgumentNullException.ThrowIfNull(cache);
        if (t_implicitWriteDepth == 0)
        {
            EvictExact(cache);
            return;
        }
        (t_deferredEvictions ??= new List<ScriptOwnerCache>()).Add(cache);
    }

    private static void FlushDeferredEvictions()
    {
        List<ScriptOwnerCache>? caches = t_deferredEvictions;
        t_deferredEvictions = null;
        if (caches is null)
            return;
        foreach (ScriptOwnerCache cache in caches)
            EvictExact(cache);
    }

    private static void EvictExact(ScriptOwnerCache cache)
    {
        lock (RegistryGate)
        {
            if (Registry.TryGetValue(cache.Owner, out ScriptOwnerCache? registered) &&
                ReferenceEquals(registered, cache))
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

    internal static void EvictAll()
        => EvictAll(resetStorageEpoch: true);

    internal static void EvictAllPreservingStorageEpoch()
        => EvictAll(resetStorageEpoch: false);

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
            s_storageEpoch = 0;
    }

    internal static void ObserveStorageEpoch(
        ulong storageEpoch,
        bool reset,
        bool requireAdvance = false)
    {
        if (storageEpoch == 0)
        {
            EvictAll();
            throw new ScriptDispatchFatalException(
                "A successful script packet response returned storage epoch zero.");
        }
        lock (RegistryGate)
        {
            if (s_storageEpoch != 0)
            {
                if (storageEpoch < s_storageEpoch)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException(
                        "Observed script storage epoch regressed.");
                }
                if (requireAdvance && storageEpoch == s_storageEpoch)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException(
                        "A successful script storage mutation did not advance storage epoch.");
                }
                reset |= storageEpoch != s_storageEpoch;
            }
            if (reset)
            {
                foreach (ScriptOwnerCache cache in Registry.Values)
                    cache.MarkEvicted();
                Registry.Clear();
                RegistryByEntity.Clear();
            }
            s_storageEpoch = storageEpoch;
        }
    }

    internal static void ObserveReferenceHandleInstallation(
        ScriptOwnerCache source,
        ulong storageEpoch,
        ulong expectedGraphRevision,
        ulong graphRevision)
    {
        ArgumentNullException.ThrowIfNull(source);
        if (storageEpoch == 0 || expectedGraphRevision == 0 ||
            expectedGraphRevision == ulong.MaxValue ||
            graphRevision != expectedGraphRevision + 1)
        {
            EvictAll();
            throw new ScriptDispatchFatalException(
                "A successful reference-handle installation returned non-canonical revisions.");
        }
        lock (RegistryGate)
        {
            source.RequireActive();
            if (!Registry.TryGetValue(source.Owner, out ScriptOwnerCache? registered) ||
                !ReferenceEquals(source, registered))
            {
                EvictAllLocked(resetStorageEpoch: true);
                throw new ScriptDispatchFatalException(
                    "The reference-handle source cache is no longer authoritative.");
            }
            if (source.GraphRevision != expectedGraphRevision ||
                Registry.Values.Any(cache =>
                    cache.Owner.EntityBits == source.Owner.EntityBits &&
                    cache.GraphRevision != 0 &&
                    cache.GraphRevision != expectedGraphRevision))
            {
                EvictAllLocked(resetStorageEpoch: true);
                throw new ScriptDispatchFatalException(
                    "Reference-handle installation observed divergent entity graph revisions.");
            }
            if (s_storageEpoch != 0)
            {
                if (storageEpoch <= s_storageEpoch)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException(
                        "A reference-handle installation did not advance the storage epoch.");
                }
                if (storageEpoch - s_storageEpoch != 1)
                {
                    EvictAllLocked(resetStorageEpoch: false);
                    s_storageEpoch = storageEpoch;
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
            s_storageEpoch = storageEpoch;
        }
    }

    internal ReadOnlyMemory<byte> FixedBytes()
        => EnsureFixed().RequireFixedBytes();

    internal T ReadFixed<T>(uint fieldId, int offset, int width)
        where T : unmanaged
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (width != Unsafe.SizeOf<T>())
            throw new InvalidOperationException(
                $"Fixed field {fieldId} width {width} does not match {typeof(T).FullName} width {Unsafe.SizeOf<T>()}.");
        ScriptOwnerCache cache = EnsureFixed();
        ReadOnlySpan<byte> bytes = cache.RequireFixedBytes();
        ValidateFixedRange(bytes.Length, offset, width, fieldId);
        return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(bytes[offset..]));
    }

    internal ReadOnlyMemory<byte> ReadFixedBytes(uint fieldId, int offset, int width)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ScriptOwnerCache cache = EnsureFixed();
        byte[] bytes = cache.RequireFixedBytes();
        ValidateFixedRange(bytes.Length, offset, width, fieldId);
        return bytes.AsMemory(offset, width);
    }

    internal void WriteFixed<T>(uint fieldId, int offset, int width, T value)
        where T : unmanaged
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (width != Unsafe.SizeOf<T>())
            throw new InvalidOperationException(
                $"Fixed field {fieldId} width {width} does not match {typeof(T).FullName} width {Unsafe.SizeOf<T>()}.");
        Span<byte> encoded = stackalloc byte[width];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(encoded), value);
        WriteFixedBytes(fieldId, offset, encoded);
    }

    internal void WriteFixedBytes(uint fieldId, int offset, ReadOnlySpan<byte> value)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        ScriptOwnerCache cache = EnsureFixed();
        byte[] fixedBytes = cache.RequireCommittedFixedBytes();
        ValidateFixedRange(fixedBytes.Length, offset, value.Length, fieldId);
        byte[] encoded = value.ToArray();
        if (t_implicitWriteDepth > 0)
        {
            ImplicitBatchForWrite().Stage(
                cache,
                fieldId,
                isFixed: true,
                fixedOffset: offset,
                expectedOwnerRevision: cache.OwnerRevision,
                expectedFieldRevision: cache.FixedRevision,
                value: encoded);
            cache._pendingFixedBytes ??= fixedBytes.ToArray();
            encoded.CopyTo(cache._pendingFixedBytes, offset);
            cache.InvalidateResolvedFixedReferences();
            return;
        }
        byte[] staged = fixedBytes.ToArray();
        encoded.CopyTo(staged, offset);
        cache._pendingFixedBytes = staged;
        cache.InvalidateResolvedFixedReferences();
        try
        {
            cache.CommitPatches(
                [new ScriptFieldPatch(fieldId, cache.FixedRevision, ScriptMutationPatchFlags.None, encoded)],
                fixedFieldIds: [fieldId]);
        }
        catch
        {
            cache._pendingFixedBytes = null;
            throw;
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
        byte[] staged = value.ToArray();
        if (t_implicitWriteDepth > 0)
        {
            ImplicitBatchForWrite().Stage(
                cache,
                fieldId,
                isFixed: false,
                fixedOffset: -1,
                expectedOwnerRevision: cache.OwnerRevision,
                expectedFieldRevision: field.Revision,
                value: staged);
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
                fixedFieldIds: ReadOnlySpan<uint>.Empty);
        }
        catch
        {
            field.DiscardPending();
            throw;
        }
    }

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
                throw new ArgumentException("A script patch batch contains a zero or duplicate field ID.", nameof(writes));
        }

        ScriptOwnerCache cache = this;
        cache.RequireActive();
        bool implicitScope = t_implicitWriteDepth > 0;
        uint[] dynamicFieldIdsToFetch = ordered
            .Where(write => write.FixedOffset < 0 &&
                (!implicitScope || !cache._dynamicFields.ContainsKey(write.FieldId)))
            .Select(static write => write.FieldId)
            .ToArray();
        bool requireFixed = ordered.Any(static write => write.FixedOffset >= 0) &&
            (!implicitScope || !cache._fixedFetched);
        if (dynamicFieldIdsToFetch.Length > 0 || requireFixed)
        {
            cache = cache.Fetch(
                dynamicFieldIdsToFetch,
                requireFixed ? ScriptFetchFlags.Fixed : ScriptFetchFlags.None,
                requireFixed);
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
                    value);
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
                    value);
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
                    patches[index].ExpectedFieldRevision);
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
                    values[index]);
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
        out ScriptOwnerCache resolvedCache)
    {
        resolvedCache = role == ScriptResolvedReferenceRole.Fixed
            ? EnsureFixed(resolveReferences: true)
            : EnsureDynamic(fieldId, resolveReferences: true);
        return resolvedCache._resolvedReferences.TryGetValue(
            new ScriptResolvedReferenceKey(fieldId, role, wireOffset),
            out value);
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

    private ScriptOwnerCache EnsureFixed(bool resolveReferences = false)
        => EnsureFixedCore(resolveReferences);

    private ScriptOwnerCache EnsureFixedCore(bool resolveReferences)
    {
        RequireActive();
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

    private ScriptOwnerCache EnsureDynamic(uint fieldId, bool resolveReferences)
        => EnsureDynamicCore(fieldId, resolveReferences);

    private ScriptOwnerCache EnsureDynamicCore(uint fieldId, bool resolveReferences)
    {
        RequireActive();
        bool hasField = _dynamicFields.ContainsKey(fieldId);
        if (hasField && (!resolveReferences || _resolvedDynamicFields.Contains(fieldId)))
            return this;
        Span<uint> fields = stackalloc uint[1];
        fields[0] = fieldId;
        ScriptFetchFlags flags = resolveReferences
            ? ScriptFetchFlags.ResolveReferences
            : ScriptFetchFlags.None;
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
        bool allowUnchangedRetry = true)
    {
        bool allSelectedCached = fieldIds.Length != 0;
        foreach (uint fieldId in fieldIds)
            allSelectedCached &= _dynamicFields.ContainsKey(fieldId);
        ulong knownRevision = (flags & ScriptFetchFlags.ResolveReferences) != 0
            ? 0
            : requireFixed && _fixedFetched || allSelectedCached
                ? OwnerRevision
                : 0;
        ScriptPacketRequest request = ScriptPacketRequests.Fetch(
            Owner,
            knownRevision,
            fieldIds,
            flags,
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
                "Script owner FETCH response was not observable; all owner caches were evicted. " +
                $"Cause: {error.Message}",
                error);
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
                    "Script owner FETCH returned UNCHANGED without a known owner revision.");
            }
            ScriptOwnerCache target = ResolveResponseTarget(
                response.Header,
                ownMutation: false,
                ownMutationChanged: false,
                out bool reset);
            if (reset && allowUnchangedRetry)
                return target.Fetch(fieldIds, flags, requireFixed, allowUnchangedRetry: false);
            if (requireFixed && !target._fixedFetched ||
                fieldIds.Length != 0 && !AllFieldsCached(target, fieldIds))
            {
                target.Poison("Native returned UNCHANGED without the requested managed cache rows.");
                throw new ScriptDispatchFatalException(
                    "Script owner fetch returned UNCHANGED for data absent from the managed cache.");
            }
            return target;
        }

        try
        {
            return InstallFetchResponse(response, fieldIds, flags, requireFixed);
        }
        catch (Exception error) when (
            error is InvalidDataException or OverflowException or ScriptDispatchFatalException)
        {
            EvictAll();
            if (error is ScriptDispatchFatalException)
                throw;
            throw new ScriptDispatchFatalException(
                "Script owner FETCH response violated the trusted packet contract.",
                error);
        }
    }

    private ScriptOwnerCache InstallFetchResponse(
        ScriptPacketResponse response,
        ReadOnlySpan<uint> requestedFieldIds,
        ScriptFetchFlags requestedFlags,
        bool requireFixed)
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
        if (snapshot.DynamicCount > ScriptPacketWire.MaxPhaseEntries ||
            snapshot.ReferenceCount > ScriptPacketWire.MaxPhaseEntries)
        {
            throw Malformed("FETCH response metadata count exceeds the ABI limit.");
        }

        ReadOnlySpan<byte> fixedBytesSpan = ScriptPacketWire.Slice(
            packet,
            snapshot.FixedOffset,
            snapshot.FixedLength,
            8,
            "fixed blob");
        ReadOnlySpan<byte> dynamicBytes = ScriptPacketWire.SliceRecords(
            packet,
            snapshot.DynamicOffset,
            snapshot.DynamicCount,
            ScriptPacketWire.DynamicFieldSize,
            "dynamic fields");
        ReadOnlySpan<byte> referenceBytes = ScriptPacketWire.SliceRecords(
            packet,
            snapshot.ReferencesOffset,
            snapshot.ReferenceCount,
            ScriptPacketWire.ResolvedReferenceSize,
            "resolved references");
        string canonicalName = DecodeName(
            packet,
            snapshot.CanonicalNameOffset,
            snapshot.CanonicalNameLength,
            "owner canonical name")
            ?? throw Malformed("FETCH response omitted the canonical owner name.");

        if (!requireFixed && !fixedBytesSpan.IsEmpty)
        {
            throw Malformed("FETCH response returned an unrequested fixed blob.");
        }
        if (metadataOnly && (snapshot.FixedOffset != 0 || snapshot.FixedLength != 0))
            throw Malformed("METADATA_ONLY FETCH returned fixed data bytes.");

        uint previousFieldId = 0;
        var parsedDynamic = new List<(ScriptDynamicFieldRecord Record, byte[] Data)>(
            checked((int)snapshot.DynamicCount));
        ulong ownerByteCount = snapshot.FixedLength;
        for (int index = 0; index < snapshot.DynamicCount; index++)
        {
            ScriptDynamicFieldRecord field = ScriptPacketWire.ReadDynamicField(
                dynamicBytes.Slice(index * ScriptPacketWire.DynamicFieldSize));
            if (field.FieldId <= previousFieldId)
                throw Malformed("FETCH dynamic fields are not unique and ascending by field ID.");
            previousFieldId = field.FieldId;
            if (field.FieldRevision == 0)
                throw Malformed($"FETCH field {field.FieldId} contains reserved revision zero.");
            if (field.DataLength > ScriptPacketWire.MaxDynamicFieldBytes)
                throw Malformed($"FETCH field {field.FieldId} exceeds the dynamic-field ABI limit.");
            if (metadataOnly && (field.DataOffset != 0 || field.DataLength != 0))
            {
                throw Malformed(
                    $"METADATA_ONLY FETCH field {field.FieldId} returned a data range.");
            }
            byte[] data = ScriptPacketWire.Slice(
                packet,
                field.DataOffset,
                field.DataLength,
                8,
                $"dynamic field {field.FieldId}").ToArray();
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
        var parsedReferences = new Dictionary<
            ScriptResolvedReferenceKey,
            ScriptResolvedReferenceValue>();
        var parsedReferenceRecords = new List<ScriptResolvedReferenceRecord>(
            checked((int)snapshot.ReferenceCount));
        uint previousOccurrence = 0;
        for (int index = 0; index < snapshot.ReferenceCount; index++)
        {
            ScriptResolvedReferenceRecord record = ScriptPacketWire.ReadResolvedReference(
                referenceBytes.Slice(index * ScriptPacketWire.ResolvedReferenceSize));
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
                if (record.Role == ScriptResolvedReferenceRole.Fixed ||
                    !ContainsSortedFieldId(requestedFieldIds, record.FieldId))
                    throw Malformed("Dynamic FETCH returned a foreign resolved-reference role or field ID.");
            }
            string? typeName = DecodeName(
                packet,
                record.CanonicalNameOffset,
                record.CanonicalNameLength,
                $"resolved reference {record.OccurrenceId} canonical name");
            ValidateResolvedReference(record, typeName);
            var key = new ScriptResolvedReferenceKey(record.FieldId, record.Role, record.WireOffset);
            if (!parsedReferences.TryAdd(key, new ScriptResolvedReferenceValue(record, typeName)))
                throw Malformed("Resolved-reference occurrence keys are not unique.");
            parsedReferenceRecords.Add(record);
        }

        ValidateFetchCanonicalRanges(
            packet,
            response.Header,
            snapshot,
            parsedDynamic,
            parsedReferenceRecords);

        byte[] fixedBytes = fixedBytesSpan.ToArray();
        ScriptOwnerCache target = ResolveResponseTarget(
            response.Header,
            ownMutation: false,
            ownMutationChanged: false,
            out bool reset);
        if (metadataOnly && !ReferenceEquals(target, this))
        {
            throw new ScriptDispatchFatalException(
                "A metadata-only reference FETCH could not preserve staged managed field bytes after a cache reset.");
        }
        if (!reset && target.StorageEpoch != 0 &&
            target.StorageEpoch == response.Header.StorageEpoch)
        {
            if (target.OwnerRevision != 0 && target.OwnerRevision != snapshot.OwnerRevision ||
                target.FixedRevision != 0 && target.FixedRevision != snapshot.FixedRevision ||
                target.GraphRevision != 0 && target.GraphRevision != snapshot.GraphRevision)
            {
                throw Malformed(
                    "Same-epoch FETCH changed an already-known owner revision.");
            }
            if (target.CanonicalOwnerName is not null &&
                !string.Equals(
                    target.CanonicalOwnerName,
                    canonicalName,
                    StringComparison.Ordinal))
            {
                throw Malformed("Same-epoch FETCH changed the canonical owner name.");
            }
            if (requireFixed && !metadataOnly && target._fixedFetched &&
                !target.RequireFixedBytes().AsSpan().SequenceEqual(fixedBytes))
            {
                throw Malformed("Same-epoch FETCH changed cached fixed bytes.");
            }
            foreach ((ScriptDynamicFieldRecord record, byte[] data) in parsedDynamic)
            {
                if (target._dynamicMetadata.TryGetValue(
                        record.FieldId,
                        out ScriptCachedDynamicMetadata known) &&
                    (known.Encoding != record.Encoding || known.Flags != record.Flags ||
                     known.Revision != record.FieldRevision))
                {
                    throw Malformed(
                        $"Same-epoch FETCH changed cached field {record.FieldId} metadata.");
                }
                if (!metadataOnly && target._dynamicFields.TryGetValue(
                        record.FieldId,
                        out ScriptCachedDynamicField? cached) &&
                    !cached.Bytes.AsSpan().SequenceEqual(data))
                {
                    throw Malformed(
                        $"Same-epoch FETCH changed cached field {record.FieldId} bytes.");
                }
            }
            if (resolveReferences)
            {
                if (requestedFieldIds.IsEmpty && target._resolvedFixedFetched &&
                    !ResolvedScopeMatches(
                        target._resolvedReferences,
                        parsedReferences,
                        static key => key.Role == ScriptResolvedReferenceRole.Fixed))
                {
                    throw Malformed(
                        "Same-epoch FETCH changed the cached fixed-reference resolution set.");
                }
                foreach (uint fieldId in requestedFieldIds)
                {
                    if (target._resolvedDynamicFields.Contains(fieldId) &&
                        !ResolvedScopeMatches(
                            target._resolvedReferences,
                            parsedReferences,
                            key => key.FieldId == fieldId))
                    {
                        throw Malformed(
                            $"Same-epoch FETCH changed cached field {fieldId} reference resolutions.");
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
            var metadata = new ScriptCachedDynamicMetadata(
                record.Encoding,
                record.Flags,
                record.FieldRevision);
            target._dynamicMetadata[record.FieldId] = metadata;
            if (metadataOnly)
            {
                if (target._dynamicFields.TryGetValue(
                        record.FieldId,
                        out ScriptCachedDynamicField? cachedMetadata))
                {
                    cachedMetadata.InstallMetadata(
                        record.Encoding,
                        record.Flags,
                        record.FieldRevision);
                }
                continue;
            }
            if (target._dynamicFields.TryGetValue(record.FieldId, out ScriptCachedDynamicField? cached))
                cached.Install(record.Encoding, record.Flags, record.FieldRevision, data);
            else
                target._dynamicFields.Add(
                    record.FieldId,
                    new ScriptCachedDynamicField(record.Encoding, record.Flags, record.FieldRevision, data));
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

        private static void ValidateStageArguments(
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

    private ScriptOwnerCache ResolveResponseTarget(
        ScriptPacketHeader header,
        bool ownMutation,
        bool ownMutationChanged,
        out bool reset)
    {
        if (header.StorageEpoch == 0)
        {
            EvictAll();
            throw new ScriptDispatchFatalException(
                "A successful script packet response requires a nonzero storage epoch.");
        }
        reset = (header.Flags & ScriptPacketFlags.ResetCaches) != 0;
        lock (RegistryGate)
        {
            if (s_storageEpoch != 0)
            {
                if (header.StorageEpoch < s_storageEpoch)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException("Script packet storage epoch regressed.");
                }
                ulong delta = header.StorageEpoch - s_storageEpoch;
                if (ownMutation && ownMutationChanged && delta == 0)
                {
                    EvictAllLocked(resetStorageEpoch: true);
                    throw new ScriptDispatchFatalException(
                        "A changed script PATCH response did not advance storage epoch.");
                }
                if (ownMutation
                        ? ownMutationChanged ? delta > 1 : delta != 0
                        : delta != 0)
                    reset = true;
            }
            if (!reset)
            {
                s_storageEpoch = header.StorageEpoch;
                return this;
            }
            foreach (ScriptOwnerCache cache in Registry.Values)
                cache.MarkEvicted();
            Registry.Clear();
            RegistryByEntity.Clear();
            s_storageEpoch = header.StorageEpoch;
            var replacement = new ScriptOwnerCache(Owner, _transport);
            Registry.Add(Owner, replacement);
            IndexOwnerLocked(Owner);
            return replacement;
        }
    }

    private static void IndexOwnerLocked(ScriptOwnerKey owner)
    {
        if (!RegistryByEntity.TryGetValue(
                owner.EntityBits,
                out HashSet<ScriptOwnerKey>? owners))
        {
            owners = new HashSet<ScriptOwnerKey>();
            RegistryByEntity.Add(owner.EntityBits, owners);
        }
        owners.Add(owner);
    }

    private static void UnindexOwnerLocked(ScriptOwnerKey owner)
    {
        if (!RegistryByEntity.TryGetValue(
                owner.EntityBits,
                out HashSet<ScriptOwnerKey>? owners))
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
        ScriptResolvedReferenceKey[] keys = _resolvedReferences.Keys
            .Where(key => key.Role == role)
            .ToArray();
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
        ScriptResolvedReferenceKey[] keys = _resolvedReferences.Keys
            .Where(key => key.FieldId == fieldId)
            .ToArray();
        foreach (ScriptResolvedReferenceKey key in keys)
            _resolvedReferences.Remove(key);
    }

    internal static bool ResolvedScopeMatches(
        IReadOnlyDictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue> existing,
        IReadOnlyDictionary<ScriptResolvedReferenceKey, ScriptResolvedReferenceValue> parsed,
        Func<ScriptResolvedReferenceKey, bool> include)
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
            if (!parsed.TryGetValue(key, out ScriptResolvedReferenceValue? candidate) ||
                !ResolvedReferenceSemanticallyEquals(value, candidate))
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
        ScriptResolvedReferenceValue right)
    {
        ScriptResolvedReferenceRecord leftRecord = left.Record;
        ScriptResolvedReferenceRecord rightRecord = right.Record;
        return leftRecord.Flags == rightRecord.Flags &&
            leftRecord.ReferenceId == rightRecord.ReferenceId &&
            leftRecord.TableOwnerId == rightRecord.TableOwnerId &&
            leftRecord.TypeId == rightRecord.TypeId &&
            leftRecord.LayoutId == rightRecord.LayoutId &&
            leftRecord.GcHandle == rightRecord.GcHandle &&
            string.Equals(
                left.CanonicalTypeName,
                right.CanonicalTypeName,
                StringComparison.Ordinal);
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
                $"Fixed field {fieldId} range [{offset}, {checked((long)offset + width)}) exceeds owned blob length {blobLength}.");
        }
    }

    private static void ValidateResolvedReference(
        ScriptResolvedReferenceRecord record,
        string? canonicalName)
    {
        bool isNull = (record.Flags & ScriptResolvedReferenceFlags.Null) != 0;
        bool hasHandle = (record.Flags & ScriptResolvedReferenceFlags.HandlePresent) != 0;
        bool hasName = (record.Flags & ScriptResolvedReferenceFlags.NamePresent) != 0;
        if (hasName != (canonicalName is not null) || hasHandle != (record.GcHandle != 0))
            throw Malformed("Resolved-reference flags disagree with optional fields.");
        if (isNull)
        {
            if (record.ReferenceId != 0 || record.TableOwnerId != 0 || record.TypeId != 0 ||
                record.LayoutId != 0 || record.GcHandle != 0 || canonicalName is not null ||
                hasHandle || hasName)
            {
                throw Malformed("Null resolved reference carries nonzero identity state.");
            }
            return;
        }
        if (record.ReferenceId == 0 || record.ReferenceId > ReferenceAttachment.MaxReferenceId ||
            record.TableOwnerId == 0 || record.TypeId == 0 || record.LayoutId == 0)
        {
            throw Malformed("Non-null resolved reference carries an incomplete identity.");
        }
    }

    private static string? DecodeName(
        ReadOnlySpan<byte> packet,
        uint offset,
        uint length,
        string label)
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
            string name = StrictUtf8.GetString(bytes);
            return name.Length == 0
                ? throw Malformed($"{label} is empty.")
                : name;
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
        IReadOnlyList<ScriptResolvedReferenceRecord> references)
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
            "FETCH dynamic metadata");
        RequireCanonicalRange(
            packet,
            ref cursor,
            snapshot.ReferencesOffset,
            checked(snapshot.ReferenceCount * ScriptPacketWire.ResolvedReferenceSize),
            "FETCH resolved-reference metadata");
        RequireCanonicalRange(
            packet,
            ref cursor,
            snapshot.FixedOffset,
            snapshot.FixedLength,
            "FETCH fixed bytes");
        foreach ((ScriptDynamicFieldRecord record, _) in dynamicFields)
        {
            RequireCanonicalRange(
                packet,
                ref cursor,
                record.DataOffset,
                record.DataLength,
                $"FETCH dynamic field {record.FieldId}");
        }
        foreach (ScriptResolvedReferenceRecord reference in references)
        {
            RequireCanonicalRange(
                packet,
                ref cursor,
                reference.CanonicalNameOffset,
                reference.CanonicalNameLength,
                $"FETCH resolved reference {reference.OccurrenceId} name");
        }
        RequireCanonicalRange(
            packet,
            ref cursor,
            snapshot.CanonicalNameOffset,
            snapshot.CanonicalNameLength,
            "FETCH owner canonical name");
        if (cursor != packet.Length ||
            header.PayloadLength != checked((uint)(cursor - payloadStart)))
        {
            throw Malformed("FETCH payload has an overlap, gap, or trailing bytes.");
        }
    }

    private static void RequireCanonicalRange(
        ReadOnlySpan<byte> packet,
        ref int cursor,
        uint offset,
        uint length,
        string label)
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

    private static void ValidatePatchCanonicalRanges(
        ScriptPacketResponse response,
        ScriptOwnerRevisionRecord revision)
    {
        int payloadStart = ScriptPacketWire.Align8(
            ScriptPacketWire.HeaderSize + ScriptPacketWire.OwnerRevisionSize);
        int payloadLength = checked(
            (int)revision.PatchResultCount * ScriptPacketWire.PatchResultSize);
        if (revision.PatchResultsOffset != payloadStart ||
            response.Header.PayloadOffset != payloadStart ||
            response.Header.PayloadLength != payloadLength ||
            response.Header.UsedBytes != checked((uint)(payloadStart + payloadLength)))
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
        ulong requestId = unchecked((ulong)Interlocked.Increment(ref s_requestId));
        if (requestId == 0)
            requestId = unchecked((ulong)Interlocked.Increment(ref s_requestId));
        return requestId;
    }

    private static ScriptDispatchFatalException Malformed(string message)
        => new($"Malformed script owner packet: {message}");
}
