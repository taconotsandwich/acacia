using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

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

    // A skipped same-value write still restamps, so every set invalidates enumerators.
    internal void Restamp() => BumpManagedVersion();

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

internal sealed partial class ScriptOwnerCache
{
    private static readonly object RegistryGate = new();
    private static readonly Dictionary<ScriptOwnerKey, ScriptOwnerCache> Registry = new();
    private static readonly Dictionary<ulong, HashSet<ScriptOwnerKey>> RegistryByEntity = new();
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
        if (t_implicitWriteDepth == 1)
            StageForeignReferenceChanges();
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
        if (t_implicitWriteDepth > 0 && cache.IsUnchangedImplicitWrite(fieldId, offset, value))
            return;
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
        if (t_implicitWriteDepth > 0 && cache.IsUnchangedImplicitWrite(fieldId, -1, value))
        {
            field.Restamp();
            return;
        }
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
}
