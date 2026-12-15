using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Acacia.Engine;

internal sealed partial class ScriptOwnerCache
{
    /// <summary>
    /// <c>u64</c> words in one fixed-field publish record: entity bits, script type
    /// ID, layout ID, attachment identity and field ID.
    /// </summary>
    internal const int FixedFieldPublishRecordWords = 5;

    [ThreadStatic]
    private static FixedBlobWriteLog? _threadFixedBlobWriteLog;

    [ThreadStatic]
    private static int _fixedFieldPublishDeferral;

    [ThreadStatic]
    private static byte[]? _fixedReadScratch;

    // Set for script owners whose transport keeps fixed fields in native blobs.
    // Those owners read and write fixed fields in place and never FETCH their
    // bytes; a FETCH only brings revisions and resolved references.
    private readonly IScriptFixedBlobHost? _fixedBlobs;
    private ScriptFixedBlob _fixedBlob;
    private FixedBlobWriteLog? _fixedBlobWriteLog;
    private List<FixedBlobWrite>? _fixedBlobWrites;

    internal bool UsesFixedBlob => _fixedBlobs is not null;

    /// <summary>
    /// Holds the publish records of committed in-place writes until the matching
    /// <see cref="EndFixedFieldPublishDeferral"/>, so a dispatch packet publishes
    /// its writes in one native call instead of one per callback.
    /// </summary>
    internal static void BeginFixedFieldPublishDeferral() => _fixedFieldPublishDeferral++;

    /// <summary>
    /// Ends one deferral scope; the outermost end publishes the held records.
    /// Throws <see cref="ScriptDispatchFatalException"/> when the host rejects them.
    /// </summary>
    internal static void EndFixedFieldPublishDeferral()
    {
        if (_fixedFieldPublishDeferral == 0)
            throw new InvalidOperationException("No fixed-field publish deferral is open.");
        if (--_fixedFieldPublishDeferral == 0)
            _threadFixedBlobWriteLog?.FlushRecords();
    }

    /// <summary>
    /// Takes a blob handed out with a dispatch entry, which spares the lookup.
    /// A blob from an older generation is ignored.
    /// </summary>
    internal void AdoptFixedBlob(ScriptFixedBlob blob)
    {
        if (
            _fixedBlobs is not null
            && blob.Generation != 0
            && (
                blob.Page != _fixedBlob.Page
                || blob.WordOffset != _fixedBlob.WordOffset
                || blob.Generation >= _fixedBlob.Generation
            )
        )
        {
            _fixedBlob = blob;
        }
    }

    internal T ReadFixed<T>(uint fieldId, int offset, int width)
        where T : unmanaged
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (width != Unsafe.SizeOf<T>())
        {
            throw new InvalidOperationException(
                $"Fixed field {fieldId} width {width} does not match {typeof(T).FullName} width {Unsafe.SizeOf<T>()}."
            );
        }
        if (_fixedBlobs is null)
        {
            ReadOnlySpan<byte> bytes = EnsureFixed().RequireFixedBytes();
            ValidateFixedRange(bytes.Length, offset, width, fieldId);
            return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(bytes[offset..]));
        }
        RequireActive();
        Span<byte> buffer = width <= 256 ? stackalloc byte[width] : FixedReadScratch(width).AsSpan(0, width);
        ReadLiveFixedBlobRange(fieldId, offset, buffer);
        return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(buffer));
    }

    /// <summary>
    /// Reads fixed-field bytes. For a blob owner the returned span uses a
    /// thread-local scratch buffer, so read it before the next fixed-field call.
    /// </summary>
    internal ReadOnlySpan<byte> ReadFixedBytes(uint fieldId, int offset, int width)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (_fixedBlobs is null)
        {
            ReadOnlySpan<byte> bytes = EnsureFixed().RequireFixedBytes();
            ValidateFixedRange(bytes.Length, offset, width, fieldId);
            return bytes.Slice(offset, width);
        }
        RequireActive();
        ScriptFixedBlob blob = EnsureLiveFixedBlob();
        ValidateFixedRange(checked((int)blob.Length), offset, width, fieldId);
        if (width == 0)
            return ReadOnlySpan<byte>.Empty;
        Span<byte> buffer = FixedReadScratch(width).AsSpan(0, width);
        ReadLiveFixedBlobRange(fieldId, offset, buffer);
        return buffer;
    }

    /// <summary>The fixed revision a fixed-field PATCH must name.</summary>
    internal ulong FixedPatchRevision() => EnsureFixed().FixedRevision;

    internal void WriteFixed<T>(uint fieldId, int offset, int width, T value)
        where T : unmanaged
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (width != Unsafe.SizeOf<T>())
            throw new InvalidOperationException(
                $"Fixed field {fieldId} width {width} does not match {typeof(T).FullName} width {Unsafe.SizeOf<T>()}."
            );
        Span<byte> encoded = stackalloc byte[width];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(encoded), value);
        WriteFixedBytes(fieldId, offset, encoded);
    }

    internal void WriteFixedBytes(uint fieldId, int offset, ReadOnlySpan<byte> value)
    {
        if (fieldId == 0)
            throw new ArgumentOutOfRangeException(nameof(fieldId));
        if (_fixedBlobs is not null)
        {
            RequireActive();
            WriteFixedBlobSlot(fieldId, offset, value);
            if (_implicitWriteDepth == 0)
                CommitFixedBlobWrites();
            return;
        }
        ScriptOwnerCache cache = EnsureFixed();
        byte[] fixedBytes = cache.RequireCommittedFixedBytes();
        ValidateFixedRange(fixedBytes.Length, offset, value.Length, fieldId);
        if (_implicitWriteDepth > 0 && cache.IsUnchangedImplicitWrite(fieldId, offset, value))
            return;
        byte[] encoded = value.ToArray();
        if (_implicitWriteDepth > 0)
        {
            ImplicitBatchForWrite()
                .Stage(
                    cache,
                    fieldId,
                    isFixed: true,
                    fixedOffset: offset,
                    expectedOwnerRevision: cache.OwnerRevision,
                    expectedFieldRevision: cache.FixedRevision,
                    value: encoded
                );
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
                fixedFieldIds: [fieldId]
            );
        }
        catch
        {
            cache._pendingFixedBytes = null;
            throw;
        }
    }

    /// <summary>
    /// Writes a batch that holds fixed fields into the blob. The dynamic fields
    /// stage or commit first, all or nothing, so a rejected batch leaves the blob
    /// untouched.
    /// </summary>
    private void WriteBatchInFixedBlob(ScriptBatchFieldWrite[] ordered)
    {
        RequireActive();
        int blobLength = checked((int)EnsureLiveFixedBlob().Length);
        List<ScriptBatchFieldWrite>? dynamicWrites = null;
        foreach (ScriptBatchFieldWrite write in ordered)
        {
            if (write.FixedOffset >= 0)
                ValidateFixedRange(blobLength, write.FixedOffset, write.Value.Length, write.FieldId);
            else
                (dynamicWrites ??= new List<ScriptBatchFieldWrite>()).Add(write);
        }
        if (dynamicWrites is not null)
            WriteBatch(dynamicWrites);
        foreach (ScriptBatchFieldWrite write in ordered)
        {
            if (write.FixedOffset >= 0)
                WriteFixedBlobSlot(write.FieldId, write.FixedOffset, write.Value.Span);
        }
        if (_implicitWriteDepth == 0)
            CommitFixedBlobWrites();
    }

    private ScriptOwnerCache EnsureFixedBlobMetadata(bool resolveReferences)
    {
        if (FixedRevision != 0 && (!resolveReferences || _resolvedFixedFetched))
            return this;
        ScriptFetchFlags flags = ScriptFetchFlags.Fixed | ScriptFetchFlags.MetadataOnly;
        if (resolveReferences)
            flags |= ScriptFetchFlags.ResolveReferences;
        return Fetch(ReadOnlySpan<uint>.Empty, flags, requireFixed: true);
    }

    private static byte[] FixedReadScratch(int width)
    {
        byte[]? scratch = _fixedReadScratch;
        if (scratch is null || scratch.Length < width)
            _fixedReadScratch = scratch = new byte[Math.Max(width, 256)];
        return scratch;
    }

    private ScriptFixedBlob EnsureLiveFixedBlob()
    {
        IScriptFixedBlobHost host = _fixedBlobs!;
        if (_fixedBlob.Generation == 0 || !host.IsLive(_fixedBlob))
            return LookupLiveFixedBlob();
        return _fixedBlob;
    }

    private ScriptFixedBlob LookupLiveFixedBlob()
    {
        StatusCode status = _fixedBlobs!.Lookup(Owner, out ScriptFixedBlob blob);
        if (status != StatusCode.Ok)
        {
            throw new ScriptPacketException(
                status == StatusCode.InvalidHandle ? ScriptPacketStatus.IdentityMismatch : ScriptPacketStatus.NotFound,
                fatal: false,
                $"Script owner {Owner.EntityBits:X}/{Owner.TypeId:X} has no live fixed-field blob: {status}."
            );
        }
        _fixedBlob = blob;
        return blob;
    }

    private bool TryEnsureLiveFixedBlob(out ScriptFixedBlob blob)
    {
        IScriptFixedBlobHost host = _fixedBlobs!;
        if (_fixedBlob.Generation == 0 || !host.IsLive(_fixedBlob))
        {
            if (host.Lookup(Owner, out ScriptFixedBlob current) != StatusCode.Ok)
            {
                blob = default;
                return false;
            }
            _fixedBlob = current;
        }
        blob = _fixedBlob;
        return true;
    }

    private void ReadLiveFixedBlobRange(uint fieldId, int offset, Span<byte> destination)
    {
        IScriptFixedBlobHost host = _fixedBlobs!;
        ScriptFixedBlob blob = EnsureLiveFixedBlob();
        ValidateFixedRange(checked((int)blob.Length), offset, destination.Length, fieldId);
        if (destination.IsEmpty || host.TryRead(blob, offset, destination))
            return;
        blob = LookupLiveFixedBlob();
        ValidateFixedRange(checked((int)blob.Length), offset, destination.Length, fieldId);
        if (!host.TryRead(blob, offset, destination))
        {
            throw new ScriptPacketException(
                ScriptPacketStatus.NotFound,
                fatal: false,
                $"Script owner {Owner.EntityBits:X}/{Owner.TypeId:X} lost its live fixed-field blob during read."
            );
        }
    }

    private void WriteFixedBlobSlot(uint fieldId, int offset, ReadOnlySpan<byte> value)
    {
        IScriptFixedBlobHost host = _fixedBlobs!;
        ScriptFixedBlob blob = EnsureLiveFixedBlob();
        ValidateFixedRange(checked((int)blob.Length), offset, value.Length, fieldId);
        Span<byte> previous =
            value.Length <= 256
                ? stackalloc byte[value.Length]
                : FixedReadScratch(value.Length).AsSpan(0, value.Length);
        if (!previous.IsEmpty && !host.TryRead(blob, offset, previous))
        {
            blob = LookupLiveFixedBlob();
            ValidateFixedRange(checked((int)blob.Length), offset, value.Length, fieldId);
            if (!host.TryRead(blob, offset, previous))
            {
                throw new ScriptPacketException(
                    ScriptPacketStatus.NotFound,
                    fatal: false,
                    $"Script owner {Owner.EntityBits:X}/{Owner.TypeId:X} lost its live fixed-field blob before write."
                );
            }
        }
        if (previous.SequenceEqual(value))
            return;
        LogFixedBlobWrite(fieldId, offset, previous);
        if (!value.IsEmpty && !host.TryWrite(blob, offset, value))
        {
            blob = LookupLiveFixedBlob();
            ValidateFixedRange(checked((int)blob.Length), offset, value.Length, fieldId);
            if (!host.TryWrite(blob, offset, value))
            {
                throw new ScriptPacketException(
                    ScriptPacketStatus.NotFound,
                    fatal: false,
                    $"Script owner {Owner.EntityBits:X}/{Owner.TypeId:X} lost its live fixed-field blob during write."
                );
            }
        }
    }

    // Keeps the bytes a field held before its first in-place write since the last
    // commit, so a failed callback can put them back.
    private void LogFixedBlobWrite(uint fieldId, int offset, ReadOnlySpan<byte> previous)
    {
        FixedBlobWriteLog log = _threadFixedBlobWriteLog ??= new FixedBlobWriteLog();
        List<FixedBlobWrite> writes = _fixedBlobWrites ??= new List<FixedBlobWrite>();
        if (!ReferenceEquals(_fixedBlobWriteLog, log))
        {
            writes.Clear();
            _fixedBlobWriteLog = log;
            log.Caches.Add(this);
        }
        foreach (FixedBlobWrite write in writes)
        {
            if (write.FieldId == fieldId && write.Offset == offset && write.Length == previous.Length)
                return;
        }
        writes.Add(new FixedBlobWrite(fieldId, offset, previous.Length, log.AppendShadow(previous)));
    }

    /// <summary>
    /// Publishes the logged in-place writes, or holds their records while a
    /// deferral is open, and forgets their old bytes.
    /// </summary>
    private static void CommitFixedBlobWrites()
    {
        FixedBlobWriteLog? log = _threadFixedBlobWriteLog;
        if (log is null || log.Caches.Count == 0)
            return;
        try
        {
            foreach (ScriptOwnerCache cache in log.Caches)
            {
                foreach (FixedBlobWrite write in cache._fixedBlobWrites!)
                    log.AddRecord(cache._fixedBlobs!, cache.Owner, write.FieldId);
            }
        }
        finally
        {
            log.Reset();
        }
        if (_fixedFieldPublishDeferral == 0)
            log.FlushRecords();
    }

    /// <summary>
    /// Puts back the bytes the logged in-place writes replaced. Owners that are
    /// gone are skipped: no live script owns their blob any more.
    /// </summary>
    private static void RestoreFixedBlobWrites()
    {
        FixedBlobWriteLog? log = _threadFixedBlobWriteLog;
        if (log is null || log.Caches.Count == 0)
            return;
        try
        {
            // Later caches of one owner logged bytes that earlier caches wrote, so
            // the restore runs newest first and ends on the oldest bytes.
            for (int index = log.Caches.Count - 1; index >= 0; index--)
                log.Caches[index].RestoreFixedBlob(log);
        }
        finally
        {
            log.Reset();
        }
    }

    private void RestoreFixedBlob(FixedBlobWriteLog log)
    {
        if (!TryEnsureLiveFixedBlob(out ScriptFixedBlob blob))
            return;
        IScriptFixedBlobHost host = _fixedBlobs!;
        int blobLength = checked((int)blob.Length);
        foreach (FixedBlobWrite write in _fixedBlobWrites!)
        {
            if (write.Offset <= blobLength - write.Length)
                _ = host.TryWrite(blob, write.Offset, log.Shadow(write));
        }
    }

    private readonly record struct FixedBlobWrite(uint FieldId, int Offset, int Length, int ShadowStart);

    private sealed class FixedBlobWriteLog
    {
        private byte[] _shadow = new byte[256];
        private int _shadowLength;
        private ulong[] _records = new ulong[FixedFieldPublishRecordWords * 32];
        private int _recordWords;
        private IScriptFixedBlobHost? _recordHost;

        internal List<ScriptOwnerCache> Caches { get; } = new();

        internal int AppendShadow(ReadOnlySpan<byte> previous)
        {
            int start = _shadowLength;
            int end = checked(start + previous.Length);
            if (end > _shadow.Length)
                Array.Resize(ref _shadow, Math.Max(end, checked(_shadow.Length * 2)));
            previous.CopyTo(_shadow.AsSpan(start));
            _shadowLength = end;
            return start;
        }

        internal ReadOnlySpan<byte> Shadow(FixedBlobWrite write) => _shadow.AsSpan(write.ShadowStart, write.Length);

        internal void Reset()
        {
            foreach (ScriptOwnerCache cache in Caches)
            {
                cache._fixedBlobWriteLog = null;
                cache._fixedBlobWrites!.Clear();
            }
            Caches.Clear();
            _shadowLength = 0;
        }

        internal void AddRecord(IScriptFixedBlobHost host, ScriptOwnerKey owner, uint fieldId)
        {
            if (_recordHost is not null && !ReferenceEquals(_recordHost, host))
                FlushRecords();
            _recordHost = host;
            int end = checked(_recordWords + FixedFieldPublishRecordWords);
            if (end > _records.Length)
                Array.Resize(ref _records, Math.Max(end, checked(_records.Length * 2)));
            Span<ulong> record = _records.AsSpan(_recordWords, FixedFieldPublishRecordWords);
            record[0] = owner.EntityBits;
            record[1] = owner.TypeId;
            record[2] = owner.LayoutId;
            record[3] = owner.TableOwnerId;
            record[4] = fieldId;
            _recordWords = end;
        }

        internal void FlushRecords()
        {
            IScriptFixedBlobHost? host = _recordHost;
            int words = _recordWords;
            _recordHost = null;
            _recordWords = 0;
            if (host is not null && words != 0)
                host.Publish(_records.AsSpan(0, words));
        }
    }
}
