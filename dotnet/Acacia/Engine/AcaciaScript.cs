using System.Buffers.Binary;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;

namespace Acacia.Engine;

/// <summary>
/// Base class for all gameplay scripts. Implement lifecycle interfaces
/// (IAwake, IStart, IUpdate, IFixedUpdate, ILateUpdate, IOnEnable,
/// IOnDisable, IOnDestroy) for the callbacks you need.
/// </summary>
public abstract class AcaciaScript : Component
{
    private static readonly System.Text.UTF8Encoding StrictUtf8 = new(false, true);
    [ThreadStatic]
    private static int s_hashReferenceScopeDepth;
    private ulong _scriptTypeId;

    internal static TResult WithHashReferenceScope<TResult>(Func<TResult> action)
    {
        ArgumentNullException.ThrowIfNull(action);
        checked { s_hashReferenceScopeDepth++; }
        try
        {
            return action();
        }
        finally
        {
            s_hashReferenceScopeDepth--;
        }
    }

    private static bool RequiresResolvedHashReferences => s_hashReferenceScopeDepth != 0;

    /// <summary>
    /// Cached xxHash64 of the fully qualified type name. Used to look up
    /// ECS-backed serialized fields without repeated hashing.
    /// </summary>
    internal ulong ScriptTypeId
    {
        get
        {
            if (_scriptTypeId == 0 &&
                !ScriptRuntime.TryGetScriptTypeId(this, out _scriptTypeId))
            {
                throw new InvalidOperationException(
                    "Script type is not registered. Build the gameplay assembly with Acacia.SourceGenerator before accessing ECS-backed script fields.");
            }
            return _scriptTypeId;
        }
    }

    public override bool Enabled
    {
        get => base.Enabled;
        set
        {
            base.Enabled = value;
            if (Entity.Inner.Bits == 0)
                return;

            var status = NativeMethods.acacia_script_set_enabled(
                Entity.Inner,
                new ScriptTypeId { Id = ScriptTypeId },
                (byte)(value ? 1 : 0));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(
                    NativeErrors.Describe("Script enabled-state change failed", status));
        }
    }

    internal void SetManagedEnabled(bool enabled)
    {
        base.Enabled = enabled;
    }

    // -----------------------------------------------------------------
    // ECS-backed field blob (script weaver)
    //
    // The IL field weaver reads and writes this script's serialized fields
    // directly through the blob's native storage. A raw pointer into ECS
    // component storage is only valid until
    // the world's structural epoch advances (a spawn/despawn/add/remove can
    // relocate the column), so the pointer is cached alongside the epoch it was
    // taken at and re-fetched the moment that epoch no longer matches.
    // -----------------------------------------------------------------

    private IntPtr _blobPtr;
    private int _blobLen;
    private ulong _blobEpoch;
    private bool _blobFetched;
    private bool _blobPinnedForTests;

    /// <summary>
    /// Test-only seam: back this DETACHED instance's woven field accessors with
    /// caller-owned pinned memory instead of ECS storage, so pure component
    /// logic (e.g. the Cinemachine resolve cores) is unit-testable without a
    /// native world. The pointer must stay pinned and outlive the instance
    /// (tests use POH arrays). The script-thread check still applies — tests
    /// mark their thread via <see cref="ScriptThread.MarkCurrent"/> — so the
    /// off-thread guarantee is never weakened. Has no effect on attached
    /// scripts in a real world, which never call this.
    /// </summary>
    internal void PinScriptFieldBlobForTests(IntPtr pinnedStorage, int length)
    {
        _blobPtr = pinnedStorage;
        _blobLen = length;
        _blobEpoch = 0;
        _blobFetched = true;
        _blobPinnedForTests = true;
    }

    /// <summary>
    /// Pure staleness decision: whether a cached blob pointer taken at
    /// <paramref name="cachedEpoch"/> is still valid for the world's
    /// <paramref name="currentEpoch"/>. A never-fetched cache is always stale.
    /// Extracted so the re-fetch policy is unit-testable without native code.
    /// </summary>
    internal static bool BlobCacheIsFresh(bool fetched, ulong cachedEpoch, ulong currentEpoch)
        => fetched && cachedEpoch == currentEpoch;

    /// <summary>
    /// The cached script-type id without triggering registration. Returns the
    /// resolved id when <see cref="ScriptTypeId"/> has already been read, else
    /// <c>0</c>. Used to enrich <see cref="EngineAccessException"/> context on the
    /// off-thread fast path, which must not do the registration work.
    /// </summary>
    internal ulong CachedScriptTypeId => _scriptTypeId;

    /// <summary>
    /// Ensure the cached field-blob pointer is valid against the world's current
    /// structural epoch, re-fetching through the FFI when stale (or on first
    /// use). Throws <see cref="EngineAccessException"/> when the storage may not
    /// be touched: from off the engine's script thread, or when the pointer
    /// cannot be obtained (the node is destroyed, the script is detached, or no
    /// world is bound on the current thread).
    /// </summary>
    internal void RefreshScriptFieldBlob()
    {
        // Thread check first: a script field blob is ECS-backed storage that is
        // only sound to touch on the engine's single script-dispatch thread. This
        // is one thread-local read on the fast path, runs before any FFI, and is
        // retained in release builds (never compiled out) so an off-thread access
        // fails loudly and cheaply instead of racing native storage.
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        // A test-pinned blob is caller-owned memory with no structural epoch;
        // it is valid for the instance's lifetime and never re-fetched.
        if (_blobPinnedForTests)
            return;

        ulong currentEpoch = NativeMethods.acacia_world_structural_epoch();
        if (BlobCacheIsFresh(_blobFetched, _blobEpoch, currentEpoch))
            return;

        var status = NativeMethods.acacia_script_get_blob_ptr(
            Entity.Inner,
            new ScriptTypeId { Id = ScriptTypeId },
            out var view);

        if (status != StatusCode.Ok || view.Base == IntPtr.Zero)
        {
            _blobFetched = false;
            _blobPtr = IntPtr.Zero;
            _blobLen = 0;
            _blobEpoch = 0;
            throw EngineAccessException.ForBlobFailure(
                GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);
        }

        _blobPtr = view.Base;
        _blobLen = checked((int)view.Len);
        _blobEpoch = view.Epoch;
        _blobFetched = true;
    }

    /// <summary>
    /// A span over this script instance's ECS-backed field blob, valid for the
    /// duration of the current synchronous access. Re-fetches the base pointer
    /// whenever the world's structural epoch has advanced since the last fetch.
    /// The woven field accessors read and write serialized fields through this.
    /// </summary>
    /// <remarks>
    /// <c>protected</c> rather than <c>internal</c>: the IL weaver replaces each
    /// Tier-1 serialized field with a same-named property whose accessors call
    /// this method. Those properties live on <see cref="AcaciaScript"/> subclasses
    /// in the game assembly, so the accessor — invoked through <c>this</c> on the
    /// derived type — needs derived, cross-assembly access. It is never part of
    /// the public API surface (a subclass calls it only from weaver-generated IL).
    /// </remarks>
    protected Span<byte> GetScriptFieldBlobSpan()
    {
        RefreshScriptFieldBlob();
        unsafe
        {
            return new Span<byte>((void*)_blobPtr, _blobLen);
        }
    }

    protected T? ReadSerializedReferenceField<T>(int offset, string storageName)
        where T : class
    {
        Span<byte> blob = GetScriptFieldBlobSpan();
        ValidateSerializedReferenceSlot(blob, offset);
        ulong referenceId = BinaryPrimitives.ReadUInt64LittleEndian(
            blob.Slice(offset, sizeof(ulong)));
        if (referenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException(
                $"Serialized reference field '{storageName}' contains invalid RID {referenceId}.");
        }

        IAcaciaReferenceObject? resolved = ScriptReferenceRuntime.ResolveScriptField(
            Entity.Inner.Bits,
            ScriptTypeId,
            storageName,
            ReferenceFieldRole.Fixed,
            aggregatePath: null,
            referenceId);
        if (resolved is null)
            return null;
        if (resolved is T typed)
            return typed;
        throw new InvalidOperationException(
            $"Native reference contract validation returned a managed object incompatible with serialized field '{storageName}'.");
    }

    protected void WriteSerializedReferenceField<T>(
        int offset,
        string storageName,
        T? value)
        where T : class
    {
        Span<byte> blob = GetScriptFieldBlobSpan();
        ValidateSerializedReferenceSlot(blob, offset);
        ulong expectedPreviousReferenceId = BinaryPrimitives.ReadUInt64LittleEndian(
            blob.Slice(offset, sizeof(ulong)));
        if (expectedPreviousReferenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException(
                $"Serialized reference field '{storageName}' contains invalid RID {expectedPreviousReferenceId}.");
        }
        ScriptReferenceRuntime.WriteScriptReferenceField(
            this,
            storageName,
            expectedPreviousReferenceId,
            value);
    }

    private static void ValidateSerializedReferenceSlot(Span<byte> blob, int offset)
    {
        if (offset < 0 || blob.Length < sizeof(ulong) || offset > blob.Length - sizeof(ulong))
        {
            throw new ArgumentOutOfRangeException(
                nameof(offset),
                $"Serialized RID slot [{offset}, {checked((long)offset + sizeof(ulong))}) exceeds script blob length {blob.Length}.");
        }
    }

    // -----------------------------------------------------------------
    // Reference-field blob accessors (Tier-2 weaver targets)
    //
    // The IL weaver rewrites each AssetRef<T>/Node/Component reference field into
    // a same-named property whose accessors call one of these helpers, so the
    // 16-byte GUID slot in the ECS field blob is the AUTHORITATIVE storage for
    // the reference (there is no managed backing field). A read materializes the
    // live object from the stored id; a write stores the target's stable id.
    // Resolution is per-access rather than cached: an AssetRef read is pure value
    // construction (no lookup), a Node/Component read is a single id->node lookup,
    // and the stored id always reflects the current blob — so a cache would only
    // add invalidation surface (setter writes, structural changes, target
    // despawn) for no material saving. The blob BASE pointer is already
    // epoch-cached by RefreshScriptFieldBlob, so repeated reads in a frame do not
    // re-fetch it. Bytes are stored RFC-4122 big-endian, matching the native blob.
    // -----------------------------------------------------------------

    private unsafe Guid ReadRefFieldGuid(int offset)
    {
        Span<byte> span = GetScriptFieldBlobSpan();
        fixed (byte* p = span)
        {
            return UuidConvert.FromBigEndian(p + offset);
        }
    }

    private unsafe void WriteRefFieldGuid(int offset, Guid value)
    {
        Span<byte> span = GetScriptFieldBlobSpan();
        fixed (byte* p = span)
        {
            UuidConvert.ToBigEndian(value, p + offset);
        }
    }

    /// <summary>
    /// Read an <see cref="AssetRef{T}"/> field from its 16-byte blob slot. An
    /// all-zero slot resolves to <see cref="AssetRef{T}.Empty"/> (asset ids are
    /// stable, so no world lookup is involved).
    /// </summary>
    protected AssetRef<T> ReadAssetRefField<T>(int offset) where T : Asset
    {
        Guid id = ReadRefFieldGuid(offset);
        return id == Guid.Empty ? AssetRef<T>.Empty : AssetRef<T>.From(id);
    }

    /// <summary>Write an <see cref="AssetRef{T}"/> field to its 16-byte blob slot.</summary>
    protected void WriteAssetRefField<T>(int offset, AssetRef<T> value) where T : Asset
        => WriteRefFieldGuid(offset, value.Id.Value);

    /// <summary>
    /// Read a node reference field from its 16-byte NodeId slot, resolving the
    /// live node through <see cref="World.TryGetNode"/>. An empty slot, a
    /// despawned target, or a dimensional-type mismatch resolves to <c>null</c>.
    /// </summary>
    protected T? ReadNodeRefField<T>(int offset) where T : Node
    {
        Guid id = ReadRefFieldGuid(offset);
        if (id == Guid.Empty)
            return null;
        return World.TryGetNode(new NodeId(id), out Node? node) ? node as T : null;
    }

    /// <summary>
    /// Write a node reference field, storing the target node's NodeId (or
    /// <see cref="Guid.Empty"/> when the node is null or no longer alive).
    /// </summary>
    protected void WriteNodeRefField(int offset, Node? node)
        => WriteRefFieldGuid(offset, node is { IsAlive: true } ? node.Id.Value : Guid.Empty);

    /// <summary>
    /// Read a component reference field. The slot stores the OWNING node's NodeId;
    /// the component is resolved via <c>node.TryGet&lt;T&gt;()</c> after the node is
    /// found. An empty slot, a despawned node, or a missing component resolves to
    /// <c>null</c>.
    /// </summary>
    protected T? ReadComponentRefField<T>(int offset) where T : Component
    {
        Guid id = ReadRefFieldGuid(offset);
        if (id == Guid.Empty)
            return null;
        if (World.TryGetNode(new NodeId(id), out Node? node) && node != null && node.TryGet<T>(out T? component))
            return component;
        return null;
    }

    /// <summary>
    /// Write a component reference field, storing the OWNING node's NodeId (or
    /// <see cref="Guid.Empty"/> when the component is null or no longer alive).
    /// </summary>
    protected void WriteComponentRefField(int offset, Component? component)
        => WriteRefFieldGuid(offset, component is { IsAlive: true } ? component.Node.Id.Value : Guid.Empty);

    // -----------------------------------------------------------------
    // Woven string-field accessors (Tier-3, first variable-size target)
    //
    // The IL weaver rewrites each serialized string field into a same-named
    // property whose accessors call these helpers, so the entity's native
    // DynamicScriptFields storage is the AUTHORITATIVE home for the string (there
    // is no managed backing field). Like the reference slots, that value survives
    // an ALC hot-reload in native ECS storage, so the generated serializer skips
    // it.
    //
    // A string is variable-size and cannot ride the fixed blob or be read through
    // a raw span, so each read would otherwise re-marshal UTF-8 bytes into a fresh
    // managed string. To keep repeated reads within a frame cheap, the getter
    // consults a per-field cache stamped with the field's native change version:
    // the version probe is a single u64 FFI read with no allocation, and the bytes
    // are re-materialised only when the stamp no longer matches. A write stores the
    // bytes natively (advancing the stamp) and refreshes the cache, so the value it
    // just wrote reads straight back from the cache on the next access.
    // -----------------------------------------------------------------

    /// <summary>
    /// Read a woven string field, materialising it from native storage only when
    /// the per-field <paramref name="cache"/> is stale against the field's current
    /// change stamp. An unassigned field (stamp <c>0</c>) reads as <c>null</c>.
    /// </summary>
    /// <remarks>
    /// <c>protected</c> for the same reason as <see cref="GetScriptFieldBlobSpan"/>:
    /// the weaver-generated accessors live on <see cref="AcaciaScript"/> subclasses
    /// in the game assembly and invoke this through <c>this</c>. Never authored API.
    /// </remarks>
    protected string? ReadStringField(ref ScriptStringFieldCache cache, string name)
    {
        // Thread check first, cheap and never compiled out — a woven accessor that
        // runs off the engine's script thread fails loudly before any FFI.
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        ulong version = FetchDynamicFieldVersion(name);
        if (cache.HasValue && cache.Version == version)
            return cache.Value;

        // Stamp 0 is the reserved absent sentinel: an unassigned string field is
        // null (its C#-default), resolved without a second copy-out call.
        cache.Value = version == 0 ? null : MaterializeStringField(name);
        cache.Version = version;
        cache.HasValue = true;
        return cache.Value;
    }

    /// <summary>
    /// Write a woven string field to native storage and refresh the per-field
    /// <paramref name="cache"/> so the just-written value reads back without
    /// re-materialising until native storage changes again.
    /// </summary>
    protected void WriteStringField(ref ScriptStringFieldCache cache, string name, string? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreStringField(name, value);
        cache.Value = value;
        cache.Version = FetchDynamicFieldVersion(name);
        cache.HasValue = true;
    }

    /// <summary>
    /// The field's current native change stamp. A non-Ok status (dead node,
    /// detached script) is a hard access failure mapped to the same
    /// <see cref="EngineAccessException"/> the blob accessors raise; an attached
    /// script with no stored value yields the reserved <c>0</c> stamp.
    /// </summary>
    private ulong FetchDynamicFieldVersion(string name)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        ulong version;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_get_dynamic_field_version(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    out version);
            }
        }

        if (status != StatusCode.Ok)
            throw EngineAccessException.ForBlobFailure(
                GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);

        return version;
    }

    /// <summary>
    /// Copy the field's stored bytes out of native storage (the two-call
    /// count-then-fill contract) and decode the length-prefixed string wire
    /// format. Only called when the stamp is non-zero (the field is present).
    /// </summary>
    private string? MaterializeStringField(string name)
    {
        byte[] payload = MaterializeDynamicFieldPayload(name);
        return payload.Length < sizeof(int) ? null : DecodeStringPayload(payload);
    }

    protected bool IsDynamicCollectionNull(string name)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);
        if (FetchDynamicFieldVersion(name) == 0)
            return true;

        byte[] payload = MaterializeDynamicFieldPayload(name);
        if (payload.Length < sizeof(int))
            throw new InvalidOperationException($"Dynamic collection field '{name}' is missing its count prefix.");
        int count = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (count < -1)
            throw new InvalidOperationException($"Dynamic collection field '{name}' has invalid count {count}.");
        return count == -1;
    }

    private byte[] MaterializeDynamicFieldPayload(string name)
    {
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            byte rawEncoding = 0;
            int requiredLen = 0;
            fixed (byte* namePtr = nameBytes)
            {
                var status = NativeMethods.acacia_script_get_dynamic_field(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    (IntPtr)(&rawEncoding),
                    IntPtr.Zero,
                    0,
                    (IntPtr)(&requiredLen));
                if (status != StatusCode.Ok)
                    throw EngineAccessException.ForBlobFailure(
                        GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);

                if (requiredLen <= 0)
                    return System.Array.Empty<byte>();

                byte[] payload = new byte[requiredLen];
                fixed (byte* outPtr = payload)
                {
                    status = NativeMethods.acacia_script_get_dynamic_field(
                        Entity.Inner,
                        new ScriptTypeId { Id = ScriptTypeId },
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        (IntPtr)(&rawEncoding),
                        (IntPtr)outPtr,
                        payload.Length,
                        (IntPtr)(&requiredLen));
                }
                if (status != StatusCode.Ok)
                    throw EngineAccessException.ForBlobFailure(
                        GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);

                return payload;
            }
        }
    }

    internal byte[] ReadReferenceCollectionPayload(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        return ScriptReferenceRuntime.ReadScriptMutationFieldBytes(this, name);
    }

    internal ulong ReferenceCollectionVersion(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        RequireCollectionThread();
        return FetchDynamicFieldVersion(name);
    }

    /// <summary>Store a string field's bytes in native storage, advancing its stamp.</summary>
    private void StoreStringField(string name, string? value)
        => StoreDynamicFieldPayload(name, EncodeStringPayload(value));

    /// <summary>
    /// Store a variable-size field's already-encoded bytes in native
    /// <c>DynamicScriptFields</c>, advancing its change stamp. Shared by the woven
    /// string setter and the whole-array assignment path, both of which restamp the
    /// field by rewriting its full payload.
    /// </summary>
    private void StoreDynamicFieldPayload(string name, byte[] payload)
    {
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* dataPtr = payload)
            {
                var status = NativeMethods.acacia_script_set_dynamic_field(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    (byte)DynamicFieldEncoding.Binary,
                    (IntPtr)dataPtr,
                    payload.Length);
                if (status != StatusCode.Ok)
                    throw EngineAccessException.ForBlobFailure(
                        GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);
            }
        }
    }

    // -----------------------------------------------------------------
    // Woven single-dimension array accessors (Tier-3 element-level)
    //
    // The IL weaver rewrites each serialized array field's element loads/stores,
    // length reads, and whole-array assignments into calls to these helpers, so
    // the entity's native DynamicScriptFields payload is the AUTHORITATIVE home for
    // the array (there is no managed backing array). Element access goes straight
    // to native storage element-by-element rather than materialising the whole
    // array on the managed heap: a read copies one element out (a single fixed-
    // width FFI copy, or the two-call count/fill for a variable-width string
    // element), a write overwrites one element in place and restamps the field, and
    // a whole-array assignment (`arr = new T[n]`, `arr = null`) rewrites the entire
    // payload. Like the woven string and reference fields, the value lives in native
    // ECS storage and survives an ALC hot-reload there, so the generated serializer
    // skips it.
    //
    // Null semantics mirror a C# array reference: a null array (no value stored, or
    // a stored null collection) reports length -1 and refuses element access, which
    // these helpers raise as NullReferenceException — exactly what `nullArray[i]` or
    // `nullArray.Length` would throw. Arrays are fixed-length: element assignment
    // never resizes, and a resize is a whole-array assignment.
    // -----------------------------------------------------------------

    /// <summary>
    /// The element count of a woven array field. A null array (native length
    /// <c>-1</c>) throws <see cref="NullReferenceException"/>, matching
    /// <c>nullArray.Length</c>.
    /// </summary>
    /// <remarks>
    /// <c>protected</c> for the same reason as <see cref="GetScriptFieldBlobSpan"/>:
    /// the weaver-generated per-field forwarders live on <see cref="AcaciaScript"/>
    /// subclasses and invoke these helpers through <c>this</c>. Never authored API.
    /// </remarks>
    protected int ReadArrayLength(string name)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        int length;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_get_array_length(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    out length);
            }
        }

        if (status != StatusCode.Ok)
            throw EngineAccessException.ForBlobFailure(
                GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);

        if (length < 0)
            throw new NullReferenceException(
                $"Array field '{name}' on script '{GetType().FullName}' is null.");

        return length;
    }

    /// <summary>
    /// Read one fixed-width (unmanaged) element of a woven array field straight out
    /// of native storage. <paramref name="tag"/> is the element's dynamic type tag,
    /// which the native side uses to bound the element width.
    /// </summary>
    protected T ReadArrayElementValue<T>(string name, int index, byte tag)
        where T : unmanaged
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        int size = Unsafe.SizeOf<T>();
        Span<byte> buffer = stackalloc byte[size];
        GetArrayElement(name, index, tag, buffer);
        return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(buffer));
    }

    /// <summary>
    /// Overwrite one fixed-width (unmanaged) element of a woven array field in
    /// native storage, restamping the field.
    /// </summary>
    protected void WriteArrayElementValue<T>(string name, int index, byte tag, T value)
        where T : unmanaged
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        int size = Unsafe.SizeOf<T>();
        Span<byte> buffer = stackalloc byte[size];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(buffer), value);
        SetArrayElement(name, index, tag, buffer);
    }

    /// <summary>
    /// Read one string element of a woven array field, decoding the length-prefixed
    /// wire format. A <c>-1</c>-prefixed (null) element reads as <c>null</c>.
    /// </summary>
    protected string? ReadArrayElementString(string name, int index)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        byte[] payload = GetArrayElementBytes(name, index, ArrayElementStringTag);
        return DecodeStringPayload(payload);
    }

    /// <summary>Overwrite one string element of a woven array field, restamping the field.</summary>
    protected void WriteArrayElementString(string name, int index, string? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        byte[] payload = EncodeStringPayload(value);
        unsafe
        {
            fixed (byte* dataPtr = payload)
            {
                SetArrayElementRaw(name, index, ArrayElementStringTag, (IntPtr)dataPtr, payload.Length);
            }
        }
    }

    /// <summary>
    /// Replace a woven array field's entire payload with the fixed-width (unmanaged)
    /// elements of <paramref name="value"/>, or a null collection when it is
    /// <c>null</c>. Backs a whole-array assignment (<c>arr = new T[n]</c>,
    /// <c>arr = null</c>), which restamps the field.
    /// </summary>
    protected void WriteArrayValue<T>(string name, byte tag, T[]? value)
        where T : unmanaged
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeArrayValuePayload(value));
    }

    /// <summary>
    /// Replace a woven string-array field's entire payload, or a null collection
    /// when <paramref name="value"/> is <c>null</c>. Restamps the field.
    /// </summary>
    protected void WriteArrayStringValue(string name, string[]? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeStringArrayPayload(value));
    }

    protected T ReadAggregateArrayElement<T>(string name, int index, Func<byte[], T> decode)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);
        byte[] payload = GetArrayElementBytes(name, index, ArrayElementAggregateTag);
        return ScriptCollectionCodec<T>.DecodeAggregate(payload, decode);
    }

    protected void WriteAggregateArrayElement<T>(
        string name,
        int index,
        T value,
        Func<T, byte[]> encode)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);
        byte[] payload = ScriptCollectionCodec<T>.EncodeAggregate(value, encode);
        SetArrayElement(name, index, ArrayElementAggregateTag, payload);
    }

    protected void WriteWholeAggregateArray<T>(string name, T[]? value, Func<T, byte[]> encode)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);
        StoreDynamicFieldPayload(name, EncodeAggregateSequence(value, encode));
    }

    /// <summary>The dynamic tag for a string element (<c>DynamicTagForCategory("string")</c>).</summary>
    private const byte ArrayElementStringTag = 13;
    private const byte ArrayElementAggregateTag = 19;

    /// <summary>
    /// Copy one element into <paramref name="destination"/> (sized to the element's
    /// fixed width). Throws <see cref="NullReferenceException"/> for a null array,
    /// <see cref="IndexOutOfRangeException"/> for an out-of-range index, and
    /// <see cref="EngineAccessException"/> for a hard access failure.
    /// </summary>
    private void GetArrayElement(string name, int index, byte tag, Span<byte> destination)
    {
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        int required;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* outPtr = destination)
            {
                status = NativeMethods.acacia_script_get_array_element(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    index,
                    tag,
                    (IntPtr)outPtr,
                    destination.Length,
                    out required);
            }
        }

        ThrowOnArrayElementStatus(status, name, index);
    }

    /// <summary>
    /// Copy one variable-width element out of native storage with the two-call
    /// count-then-fill contract, returning its exact bytes. Used for string
    /// elements whose length is not known a priori.
    /// </summary>
    private byte[] GetArrayElementBytes(string name, int index, byte tag)
    {
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                int required;
                StatusCode status = NativeMethods.acacia_script_get_array_element(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    index,
                    tag,
                    IntPtr.Zero,
                    0,
                    out required);
                ThrowOnArrayElementStatus(status, name, index);

                if (required <= 0)
                    return System.Array.Empty<byte>();

                byte[] payload = new byte[required];
                fixed (byte* outPtr = payload)
                {
                    status = NativeMethods.acacia_script_get_array_element(
                        Entity.Inner,
                        new ScriptTypeId { Id = ScriptTypeId },
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        index,
                        tag,
                        (IntPtr)outPtr,
                        payload.Length,
                        out required);
                }
                ThrowOnArrayElementStatus(status, name, index);
                return payload;
            }
        }
    }

    /// <summary>Overwrite one element with the bytes in <paramref name="source"/>.</summary>
    private void SetArrayElement(string name, int index, byte tag, ReadOnlySpan<byte> source)
    {
        unsafe
        {
            fixed (byte* dataPtr = source)
            {
                SetArrayElementRaw(name, index, tag, (IntPtr)dataPtr, source.Length);
            }
        }
    }

    private void SetArrayElementRaw(string name, int index, byte tag, IntPtr dataPtr, int dataLen)
    {
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_set_array_element(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    index,
                    tag,
                    dataPtr,
                    dataLen);
            }
        }

        ThrowOnArrayElementStatus(status, name, index);
    }

    /// <summary>
    /// Map the array-element FFI status to the exception a C# array access would
    /// raise: a null array to <see cref="NullReferenceException"/>, an out-of-range
    /// index to <see cref="IndexOutOfRangeException"/>, and any other hard failure
    /// (dead node, detached script) to <see cref="EngineAccessException"/>.
    /// </summary>
    private void ThrowOnArrayElementStatus(StatusCode status, string name, int index)
    {
        switch (status)
        {
            case StatusCode.Ok:
                return;
            case StatusCode.ComponentNotFound:
                throw new NullReferenceException(
                    $"Array field '{name}' on script '{GetType().FullName}' is null.");
            case StatusCode.InvalidArgument:
                throw new IndexOutOfRangeException(
                    $"Index {index} is out of range for array field '{name}' on script '{GetType().FullName}'.");
            default:
                throw EngineAccessException.ForBlobFailure(
                    GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);
        }
    }

    /// <summary>
    /// Encode the fixed-width array wire format the native array codec reads: a
    /// little-endian <c>Int32</c> element count (<c>-1</c> for a null array)
    /// followed by each element's raw little-endian bytes.
    /// </summary>
    private static byte[] EncodeArrayValuePayload<T>(T[]? value) where T : unmanaged
    {
        if (value == null)
        {
            byte[] nullPayload = new byte[4];
            System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(nullPayload, -1);
            return nullPayload;
        }

        int size = Unsafe.SizeOf<T>();
        byte[] payload = new byte[4 + (size * value.Length)];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, value.Length);
        Span<byte> cursor = payload.AsSpan(4);
        for (int i = 0; i < value.Length; i++)
        {
            Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(cursor), value[i]);
            cursor = cursor.Slice(size);
        }

        return payload;
    }

    /// <summary>
    /// Encode the string array wire format: a little-endian <c>Int32</c> element
    /// count (<c>-1</c> for a null array) followed by each element's length-prefixed
    /// UTF-8 bytes (a <c>-1</c> prefix for a null element).
    /// </summary>
    private static byte[] EncodeStringArrayPayload(string[]? value)
    {
        using var ms = new System.IO.MemoryStream();
        using var writer = new System.IO.BinaryWriter(ms);
        if (value == null)
        {
            writer.Write(-1);
        }
        else
        {
            writer.Write(value.Length);
            foreach (string? element in value)
            {
                byte[] elementPayload = EncodeStringPayload(element);
                writer.Write(elementPayload);
            }
        }

        writer.Flush();
        return ms.ToArray();
    }

    private static byte[] EncodeAggregateSequence<T>(
        System.Collections.Generic.IReadOnlyList<T>? value,
        Func<T, byte[]> encode)
    {
        ArgumentNullException.ThrowIfNull(encode);
        using var stream = new System.IO.MemoryStream();
        using var writer = new System.IO.BinaryWriter(stream);
        if (value == null)
        {
            writer.Write(-1);
        }
        else
        {
            writer.Write(value.Count);
            for (int index = 0; index < value.Count; index++)
                writer.Write(ScriptCollectionCodec<T>.EncodeAggregate(value[index], encode));
        }
        writer.Flush();
        return stream.ToArray();
    }

    /// <summary>
    /// Encode a string to the native dynamic scalar-string wire format: a
    /// little-endian <c>Int32</c> length
    /// prefix (<c>-1</c> for null) followed by the UTF-8 bytes.
    /// </summary>
    private static byte[] EncodeStringPayload(string? value)
    {
        if (value == null)
        {
            byte[] nullPayload = new byte[4];
            System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(nullPayload, -1);
            return nullPayload;
        }

        byte[] utf8 = StrictUtf8.GetBytes(value);
        byte[] payload = new byte[4 + utf8.Length];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, utf8.Length);
        utf8.CopyTo(payload, 4);
        return payload;
    }

    /// <summary>Decode the length-prefixed string wire format; a <c>-1</c> prefix is null.</summary>
    private static string? DecodeStringPayload(byte[] payload)
    {
        if (payload.Length < 4)
            return null;

        int length = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(payload);
        if (length < 0)
            return null;
        if (length > payload.Length - 4)
            length = payload.Length - 4;
        return System.Text.Encoding.UTF8.GetString(payload, 4, length);
    }

    // -----------------------------------------------------------------
    // Woven reference-element array/list accessors (Tier-4 ref elements)
    //
    // A collection element typed AssetRef<T>, Node, or a Component subclass is
    // stored as a 16-byte RFC-4122 big-endian GUID element -- the same slot shape
    // a fixed reference field uses -- so the native array/list codec (which treats
    // element tags 17/18 as fixed 16-byte elements) needs no change. These helpers
    // marshal one element between that stored GUID and the live object exactly like
    // the fixed ref-field accessors: an AssetRef is pure value construction, a Node
    // is one id->node lookup, a Component is an id->node lookup then a typed
    // component fetch, and a write stores the target's stable id (Guid.Empty for a
    // null or no-longer-alive target). The array forwarders call the typed helpers
    // (protected, emitted onto game-assembly subclasses); the list shim calls the
    // raw-GUID entry points (internal, the shim lives in this assembly).
    // -----------------------------------------------------------------

    /// <summary>Asset-reference element tag (a 16-byte GUID element).</summary>
    private const byte ArrayElementAssetRefTag = 17;

    /// <summary>Node/Component reference element tag (a 16-byte GUID element).</summary>
    private const byte ArrayElementNodeRefTag = 18;

    /// <summary>Read one 16-byte GUID element out of native storage (RFC-4122 big-endian).</summary>
    private Guid ReadArrayElementGuid(string name, int index, byte tag)
    {
        Span<byte> buffer = stackalloc byte[16];
        GetArrayElement(name, index, tag, buffer);
        unsafe
        {
            fixed (byte* p = buffer)
                return UuidConvert.FromBigEndian(p);
        }
    }

    /// <summary>Overwrite one 16-byte GUID element in native storage, restamping the field.</summary>
    private void WriteArrayElementGuid(string name, int index, byte tag, Guid value)
    {
        Span<byte> buffer = stackalloc byte[16];
        unsafe
        {
            fixed (byte* p = buffer)
                UuidConvert.ToBigEndian(value, p);
        }
        SetArrayElement(name, index, tag, buffer);
    }

    /// <summary>Read one <see cref="AssetRef{T}"/> element; an all-zero slot is <see cref="AssetRef{T}.Empty"/>.</summary>
    protected AssetRef<T> ReadArrayElementAssetRef<T>(string name, int index) where T : Asset
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        Guid id = ReadArrayElementGuid(name, index, ArrayElementAssetRefTag);
        return id == Guid.Empty ? AssetRef<T>.Empty : AssetRef<T>.From(id);
    }

    /// <summary>Overwrite one <see cref="AssetRef{T}"/> element, restamping the field.</summary>
    protected void WriteArrayElementAssetRef<T>(string name, int index, AssetRef<T> value) where T : Asset
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        WriteArrayElementGuid(name, index, ArrayElementAssetRefTag, value.Id.Value);
    }

    /// <summary>Read one node-reference element, resolving the live node; empty/dead/mismatch is <c>null</c>.</summary>
    protected T? ReadArrayElementNode<T>(string name, int index) where T : Node
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        Guid id = ReadArrayElementGuid(name, index, ArrayElementNodeRefTag);
        if (id == Guid.Empty)
            return null;
        return World.TryGetNode(new NodeId(id), out Node? node) ? node as T : null;
    }

    /// <summary>Overwrite one node-reference element, storing the node's id (empty for null/dead).</summary>
    protected void WriteArrayElementNodeRef(string name, int index, Node? node)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        WriteArrayElementGuid(
            name, index, ArrayElementNodeRefTag, node is { IsAlive: true } ? node.Id.Value : Guid.Empty);
    }

    /// <summary>Read one component-reference element via the owning node; empty/dead/missing is <c>null</c>.</summary>
    protected T? ReadArrayElementComponent<T>(string name, int index) where T : Component
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        Guid id = ReadArrayElementGuid(name, index, ArrayElementNodeRefTag);
        if (id == Guid.Empty)
            return null;
        if (World.TryGetNode(new NodeId(id), out Node? node) && node != null && node.TryGet<T>(out T? component))
            return component;
        return null;
    }

    /// <summary>Overwrite one component-reference element, storing the OWNING node's id (empty for null/dead).</summary>
    protected void WriteArrayElementComponentRef(string name, int index, Component? component)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        WriteArrayElementGuid(
            name, index, ArrayElementNodeRefTag, component is { IsAlive: true } ? component.Node.Id.Value : Guid.Empty);
    }

    /// <summary>Replace a whole <see cref="AssetRef{T}"/> array field, restamping the field.</summary>
    protected void WriteArrayAssetRefValue<T>(string name, AssetRef<T>[]? value) where T : Asset
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        Guid[]? guids = null;
        if (value != null)
        {
            guids = new Guid[value.Length];
            for (int i = 0; i < value.Length; i++)
                guids[i] = value[i].Id.Value;
        }

        StoreDynamicFieldPayload(name, EncodeGuidArrayPayload(guids));
    }

    /// <summary>Replace a whole node-reference array field, restamping the field.</summary>
    protected void WriteArrayNodeRefValue(string name, Node[]? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        Guid[]? guids = null;
        if (value != null)
        {
            guids = new Guid[value.Length];
            for (int i = 0; i < value.Length; i++)
                guids[i] = value[i] is { IsAlive: true } node ? node.Id.Value : Guid.Empty;
        }

        StoreDynamicFieldPayload(name, EncodeGuidArrayPayload(guids));
    }

    /// <summary>Replace a whole component-reference array field, restamping the field.</summary>
    protected void WriteArrayComponentRefValue(string name, Component[]? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        Guid[]? guids = null;
        if (value != null)
        {
            guids = new Guid[value.Length];
            for (int i = 0; i < value.Length; i++)
                guids[i] = value[i] is { IsAlive: true } component ? component.Node.Id.Value : Guid.Empty;
        }

        StoreDynamicFieldPayload(name, EncodeGuidArrayPayload(guids));
    }

    /// <summary>
    /// Encode the fixed-width reference-collection wire format: a little-endian
    /// <c>Int32</c> element count (<c>-1</c> for a null collection) followed by each
    /// element's 16 RFC-4122 big-endian GUID bytes. Shared by the whole-array/whole-
    /// list reference writers and the list shim's bulk replace.
    /// </summary>
    private static byte[] EncodeGuidArrayPayload(Guid[]? guids)
    {
        if (guids == null)
        {
            byte[] nullPayload = new byte[4];
            System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(nullPayload, -1);
            return nullPayload;
        }

        byte[] payload = new byte[4 + (16 * guids.Length)];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, guids.Length);
        unsafe
        {
            fixed (byte* p = payload)
            {
                for (int i = 0; i < guids.Length; i++)
                    UuidConvert.ToBigEndian(guids[i], p + 4 + (16 * i));
            }
        }

        return payload;
    }

    // -----------------------------------------------------------------
    // Woven List<T> shim entry points (Tier-4)
    //
    // A woven List<T> field shares the array element layer above for element
    // get/set/length and whole-field assignment, and adds the two variable-length
    // structural primitives (grow/shrink) below. The IL weaver rewrites each list
    // field into a per-field getter returning an AcaciaScriptList<T> bound to
    // (this, fieldName); that shim reaches back through these entry points, which
    // is why they are internal (the shim lives in this assembly) rather than the
    // protected the array forwarders use (they are emitted onto game-assembly
    // subclasses). Unlike the array value helpers, the value-element entry points
    // carry no `unmanaged` constraint: the shim's element type is unconstrained
    // (it may be string), and Unsafe.SizeOf/ReadUnaligned/WriteUnaligned impose
    // none, so a single generic shim serves both the value and string element
    // layouts (the string layout takes the string overloads; the value overloads
    // are compiled but unreachable for a string list).
    // -----------------------------------------------------------------

    /// <summary>The element count of a woven list; a null list throws <see cref="NullReferenceException"/>.</summary>
    internal int ListCount(string name) => ReadArrayLength(name);

    /// <summary>The list field's native change stamp, polled by an enumerator for invalidation.</summary>
    internal ulong ListVersion(string name) => FetchDynamicFieldVersion(name);

    /// <summary>Read one fixed-width (value) element, marshaling without an <c>unmanaged</c> constraint.</summary>
    internal T ListGetValueElement<T>(string name, int index, byte tag)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        int size = Unsafe.SizeOf<T>();
        Span<byte> buffer = stackalloc byte[size];
        GetArrayElement(name, index, tag, buffer);
        return Unsafe.ReadUnaligned<T>(ref MemoryMarshal.GetReference(buffer));
    }

    /// <summary>Overwrite one fixed-width (value) element in place, restamping the field.</summary>
    internal void ListSetValueElement<T>(string name, int index, byte tag, T value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        int size = Unsafe.SizeOf<T>();
        Span<byte> buffer = stackalloc byte[size];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(buffer), value);
        SetArrayElement(name, index, tag, buffer);
    }

    /// <summary>Read one string element, decoding the length-prefixed wire format.</summary>
    internal string? ListGetStringElement(string name, int index) => ReadArrayElementString(name, index);

    /// <summary>Overwrite one string element in place, restamping the field.</summary>
    internal void ListSetStringElement(string name, int index, string? value)
        => WriteArrayElementString(name, index, value);

    /// <summary>Replace the whole list payload with fixed-width (value) elements, restamping the field.</summary>
    internal void ListReplaceValues<T>(string name, byte tag, T[]? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeValuePayloadUnconstrained(value));
    }

    /// <summary>Replace the whole list payload with string elements, restamping the field.</summary>
    internal void ListReplaceStrings(string name, string[]? value) => WriteArrayStringValue(name, value);

    /// <summary>
    /// Bind (and return) the live <see cref="AcaciaScriptList{T}"/> view over a woven
    /// <c>List&lt;T&gt;</c> field. Called only by weaver-generated per-field shim
    /// getters, which cache the result on the instance and bake the field name,
    /// element tag, and string-vs-value discriminant as constants. A fresh managed
    /// instance (after an ALC hot-reload, or a clone) starts with a null cache and
    /// re-binds lazily, so the shim never outlives the instance it is bound to.
    /// </summary>
    protected AcaciaScriptList<T> CreateListShim<T>(string name, byte elementTag, bool isStringElement)
        => new AcaciaScriptList<T>(this, name, elementTag, isStringElement);

    protected AcaciaScriptList<T> CreateAggregateListShim<T>(
        string name,
        Func<T, byte[]> encode,
        Func<byte[], T> decode)
        => new(this, name, ScriptCollectionCodec<T>.CreateAggregate(encode, decode));

    protected AcaciaScriptList<T> CreateSerializedReferenceListShim<T>(string name)
        where T : class
        => new(
            ScriptReferenceCollectionStorageBackend.For(this),
            name,
            ScriptCollectionCodec<T>.CreateReferenceRid());

    protected void WriteWholeSerializedReferenceList<T>(
        string name,
        System.Collections.Generic.List<T>? value)
        where T : class
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReplaceWholeList(name, value, ScriptCollectionCodec<T>.CreateReferenceRid());

    protected T? ReadSerializedReferenceArrayElement<T>(string name, int index)
        where T : class
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReadReferenceArrayElement<T>(name, index);

    protected void WriteSerializedReferenceArrayElement<T>(
        string name,
        int index,
        T? value)
        where T : class
        => ScriptReferenceCollectionStorageBackend.For(this)
            .WriteReferenceArrayElement(name, index, value);

    protected void WriteWholeSerializedReferenceArray<T>(string name, T[]? value)
        where T : class
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReplaceWholeReferenceArray(name, value);

    protected AcaciaScriptDictionary<TKey, TValue> CreateSerializedReferenceDictionaryValueShim<TKey, TValue>(
        string name,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey)
        where TKey : notnull
        where TValue : class
        => new(
            ScriptReferenceCollectionStorageBackend.For(this),
            name,
            CreateCollectionRoleCodec(
                keyTag,
                encodeKey,
                decodeKey,
                isHashRole: true),
            ScriptCollectionCodec<TValue>.CreateReferenceRid());

    protected void WriteWholeSerializedReferenceDictionary<TKey, TValue>(
        string name,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        System.Collections.Generic.Dictionary<TKey, TValue>? value)
        where TKey : notnull
        where TValue : class
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReplaceWholeDictionary(
                name,
                value,
                CreateCollectionRoleCodec(
                    keyTag,
                    encodeKey,
                    decodeKey,
                    isHashRole: true),
                ScriptCollectionCodec<TValue>.CreateReferenceRid());

    protected AcaciaScriptHashSet<T> CreateSerializedReferenceHashSetShim<T>(string name)
        where T : class
        => new(
            ScriptReferenceCollectionStorageBackend.For(this),
            name,
            ScriptCollectionCodec<T>.CreateReferenceRid());

    protected void WriteWholeSerializedReferenceHashSet<T>(
        string name,
        System.Collections.Generic.HashSet<T>? value)
        where T : class
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReplaceWholeSet(name, value, ScriptCollectionCodec<T>.CreateReferenceRid());

    protected int ReadReferenceAggregateArrayLength<T>(
        string name,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode)
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReadArrayLength(
                name,
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false));

    protected T ReadReferenceAggregateArrayElement<T>(
        string name,
        int index,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode)
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReadArrayElement(
                name,
                index,
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false));

    protected void WriteReferenceAggregateArrayElement<T>(
        string name,
        int index,
        T value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode)
        => ScriptReferenceCollectionStorageBackend.For(this)
            .WriteArrayElement(
                name,
                index,
                value,
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false));

    protected void WriteWholeReferenceAggregateArray<T>(
        string name,
        T[]? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode)
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReplaceWholeArray(
                name,
                value,
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false));

    protected AcaciaScriptList<T> CreateReferenceAggregateListShim<T>(
        string name,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode)
        => new(
            ScriptReferenceCollectionStorageBackend.For(this),
            name,
            CreateReferenceAggregateCollectionRoleCodec(
                encode,
                decode,
                isHashRole: false));

    protected void WriteWholeReferenceAggregateList<T>(
        string name,
        System.Collections.Generic.List<T>? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode)
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReplaceWholeList(
                name,
                value,
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false));

    protected AcaciaScriptDictionary<TKey, TValue>
        CreateReferenceAggregateDictionaryValueShim<TKey, TValue>(
            string name,
            byte keyTag,
            Func<TKey, byte[]>? encodeKey,
            Func<byte[], TKey>? decodeKey,
            AcaciaReferenceValueEncoder<TValue> encodeValue,
            AcaciaReferenceAggregateDecoder<TValue> decodeValue)
        where TKey : notnull
        => new(
            ScriptReferenceCollectionStorageBackend.For(this),
            name,
            CreateCollectionRoleCodec(
                keyTag,
                encodeKey,
                decodeKey,
                isHashRole: true),
            CreateReferenceAggregateCollectionRoleCodec(
                encodeValue,
                decodeValue,
                isHashRole: false));

    protected void WriteWholeReferenceAggregateDictionary<TKey, TValue>(
        string name,
        byte keyTag,
        Func<TKey, byte[]>? encodeKey,
        Func<byte[], TKey>? decodeKey,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        AcaciaReferenceValueEncoder<TValue> encodeValue,
        AcaciaReferenceAggregateDecoder<TValue> decodeValue)
        where TKey : notnull
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReplaceWholeDictionary(
                name,
                value,
                CreateCollectionRoleCodec(
                    keyTag,
                    encodeKey,
                    decodeKey,
                    isHashRole: true),
                CreateReferenceAggregateCollectionRoleCodec(
                    encodeValue,
                    decodeValue,
                    isHashRole: false));

    protected AcaciaScriptHashSet<T> CreateReferenceAggregateHashSetShim<T>(
        string name,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode)
        => new(
            ScriptReferenceCollectionStorageBackend.For(this),
            name,
            CreateReferenceAggregateCollectionRoleCodec(
                encode,
                decode,
                isHashRole: true));

    protected void WriteWholeReferenceAggregateHashSet<T>(
        string name,
        System.Collections.Generic.HashSet<T>? value,
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode)
        => ScriptReferenceCollectionStorageBackend.For(this)
            .ReplaceWholeSet(
                name,
                value,
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: true));

    // ------------------------------------------------------------------
    // List reference-element entry points (Tier-4 ref elements)
    //
    // A reference-element list marshals through a 16-byte GUID per element (the
    // same slot the fixed ref fields use). The shim reads/writes one element as a
    // raw GUID through the entry points below, and materializes the live object
    // through a pair of resolve/extract delegates that the ref factories bake in.
    // The delegates are built inside a constraint-carrying factory (so the Node and
    // Component lookups compile) and closed over the concrete element type, which is
    // why the shim itself keeps its element type unconstrained.
    // ------------------------------------------------------------------

    /// <summary>Read one 16-byte GUID list element out of native storage.</summary>
    internal Guid ListGetRefElement(string name, int index, byte tag)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        return ReadArrayElementGuid(name, index, tag);
    }

    /// <summary>Overwrite one 16-byte GUID list element in place, restamping the field.</summary>
    internal void ListSetRefElement(string name, int index, byte tag, Guid value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        WriteArrayElementGuid(name, index, tag, value);
    }

    /// <summary>Grow a woven reference list by one 16-byte GUID element.</summary>
    internal void ListInsertRefElement(string name, int index, byte tag, Guid value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        Span<byte> buffer = stackalloc byte[16];
        unsafe
        {
            fixed (byte* p = buffer)
                UuidConvert.ToBigEndian(value, p);
            fixed (byte* dataPtr = buffer)
                ListInsertRaw(name, index, tag, (IntPtr)dataPtr, 16);
        }
    }

    /// <summary>Replace a woven reference list's entire payload from the shim's bulk paths.</summary>
    internal void ListReplaceRefs(string name, Guid[]? values)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeGuidArrayPayload(values));
    }

    /// <summary>Bind a live view over a woven <c>List&lt;AssetRef&lt;T&gt;&gt;</c> field.</summary>
    protected AcaciaScriptList<T> CreateAssetRefListShim<T>(string name)
        => new AcaciaScriptList<T>(this, name, ArrayElementAssetRefTag, GuidToAssetRef<T>, AssetRefToGuid<T>);

    /// <summary>Bind a live view over a woven <c>List&lt;T&gt;</c> field of node references.</summary>
    protected AcaciaScriptList<T> CreateNodeRefListShim<T>(string name) where T : Node
        => new AcaciaScriptList<T>(this, name, ArrayElementNodeRefTag, ResolveNodeElement<T>, ExtractNodeElement);

    /// <summary>Bind a live view over a woven <c>List&lt;T&gt;</c> field of component references.</summary>
    protected AcaciaScriptList<T> CreateComponentRefListShim<T>(string name) where T : Component
        => new AcaciaScriptList<T>(this, name, ArrayElementNodeRefTag, ResolveComponentElement<T>, ExtractComponentElement);

    /// <summary>Reinterpret a stored GUID as an <see cref="AssetRef{T}"/> (layout-identical to <see cref="Guid"/>).</summary>
    private static T GuidToAssetRef<T>(Guid id) => Unsafe.As<Guid, T>(ref id);

    /// <summary>Reinterpret an <see cref="AssetRef{T}"/> element as its stored GUID.</summary>
    private static Guid AssetRefToGuid<T>(T value) => Unsafe.As<T, Guid>(ref value);

    /// <summary>Resolve a node-reference list element; empty/dead/mismatch is <c>null</c>.</summary>
    private static T ResolveNodeElement<T>(Guid id) where T : Node
    {
        if (id == Guid.Empty)
            return null!;
        return World.TryGetNode(new NodeId(id), out Node? node) ? (node as T)! : null!;
    }

    /// <summary>Extract a node-reference list element's stored id (empty for null/dead).</summary>
    private static Guid ExtractNodeElement<T>(T value) where T : Node
        => value is { IsAlive: true } node ? node.Id.Value : Guid.Empty;

    /// <summary>Resolve a component-reference list element via the owning node; empty/dead/missing is <c>null</c>.</summary>
    private static T ResolveComponentElement<T>(Guid id) where T : Component
    {
        if (id == Guid.Empty)
            return null!;
        return World.TryGetNode(new NodeId(id), out Node? node) && node != null && node.TryGet<T>(out T? component)
            ? component!
            : null!;
    }

    /// <summary>Extract a component-reference list element's OWNING node id (empty for null/dead).</summary>
    private static Guid ExtractComponentElement<T>(T value) where T : Component
        => value is { IsAlive: true } component ? component.Node.Id.Value : Guid.Empty;

    /// <summary>Replace a woven <c>List&lt;AssetRef&lt;T&gt;&gt;</c> field from a whole-list assignment.</summary>
    protected void WriteWholeListAssetRefs<T>(string name, System.Collections.Generic.List<T>? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeGuidListPayload(value, AssetRefToGuid<T>));
    }

    /// <summary>Replace a woven node-reference list field from a whole-list assignment.</summary>
    protected void WriteWholeListNodeRefs<T>(string name, System.Collections.Generic.List<T>? value) where T : Node
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeGuidListPayload(value, ExtractNodeElement));
    }

    /// <summary>Replace a woven component-reference list field from a whole-list assignment.</summary>
    protected void WriteWholeListComponentRefs<T>(string name, System.Collections.Generic.List<T>? value) where T : Component
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeGuidListPayload(value, ExtractComponentElement));
    }

    /// <summary>Encode a whole reference list to the shared GUID-collection wire format (<c>null</c> list is <c>-1</c>).</summary>
    private static byte[] EncodeGuidListPayload<T>(System.Collections.Generic.List<T>? value, Func<T, Guid> extract)
    {
        if (value == null)
            return EncodeGuidArrayPayload(null);

        Guid[] guids = new Guid[value.Count];
        for (int i = 0; i < value.Count; i++)
            guids[i] = extract(value[i]);
        return EncodeGuidArrayPayload(guids);
    }

    /// <summary>
    /// Replace a woven value-element list's entire payload from a whole-list
    /// assignment (<c>field = new List&lt;T&gt;{ ... }</c>, <c>field = null</c>),
    /// restamping the field. The weaver-emitted set-all forwarder passes the
    /// assigned <see cref="System.Collections.Generic.List{T}"/> straight through.
    /// </summary>
    protected void WriteWholeListValue<T>(string name, byte tag, System.Collections.Generic.List<T>? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeValuePayloadUnconstrained(value?.ToArray()));
    }

    /// <summary>Replace a woven string-element list's entire payload from a whole-list assignment.</summary>
    protected void WriteWholeListStrings(string name, System.Collections.Generic.List<string>? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreDynamicFieldPayload(name, EncodeStringArrayPayload(value?.ToArray()));
    }

    protected void WriteWholeAggregateList<T>(
        string name,
        System.Collections.Generic.List<T>? value,
        Func<T, byte[]> encode)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);
        StoreDynamicFieldPayload(name, EncodeAggregateSequence(value, encode));
    }

    internal T ListGetAggregateElement<T>(
        string name,
        int index,
        ScriptCollectionCodec<T> codec)
    {
        RequireCollectionThread();
        return codec.Decode(GetArrayElementBytes(name, index, codec.Tag));
    }

    internal void ListSetAggregateElement<T>(
        string name,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        RequireCollectionThread();
        SetArrayElement(name, index, codec.Tag, codec.Encode(value));
    }

    internal void ListInsertAggregateElement<T>(
        string name,
        int index,
        T value,
        ScriptCollectionCodec<T> codec)
    {
        RequireCollectionThread();
        byte[] payload = codec.Encode(value);
        unsafe
        {
            fixed (byte* data = payload)
                ListInsertRaw(name, index, codec.Tag, (IntPtr)data, payload.Length);
        }
    }

    internal void ListReplaceAggregates<T>(
        string name,
        T[] values,
        ScriptCollectionCodec<T> codec)
    {
        RequireCollectionThread();
        using var stream = new System.IO.MemoryStream();
        using var writer = new System.IO.BinaryWriter(stream);
        writer.Write(values.Length);
        foreach (T value in values)
            writer.Write(codec.Encode(value));
        writer.Flush();
        StoreDynamicFieldPayload(name, stream.ToArray());
    }

    /// <summary>
    /// Grow a woven list by one element (<c>List&lt;T&gt;.Add</c> / <c>Insert</c>).
    /// <paramref name="index"/> is <c>-1</c> to append. A null list throws
    /// <see cref="NullReferenceException"/>.
    /// </summary>
    internal void ListInsertValueElement<T>(string name, int index, byte tag, T value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        int size = Unsafe.SizeOf<T>();
        Span<byte> buffer = stackalloc byte[size];
        Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(buffer), value);
        unsafe
        {
            fixed (byte* dataPtr = buffer)
            {
                ListInsertRaw(name, index, tag, (IntPtr)dataPtr, size);
            }
        }
    }

    /// <summary>Grow a woven string list by one element.</summary>
    internal void ListInsertStringElement(string name, int index, string? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        byte[] payload = EncodeStringPayload(value);
        unsafe
        {
            fixed (byte* dataPtr = payload)
            {
                ListInsertRaw(name, index, ArrayElementStringTag, (IntPtr)dataPtr, payload.Length);
            }
        }
    }

    /// <summary>Shrink a woven list by removing element <paramref name="index"/>.</summary>
    internal void ListRemoveElement(string name, int index, byte tag)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_list_remove_element(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    index,
                    tag);
            }
        }

        ThrowOnArrayElementStatus(status, name, index);
    }

    private void ListInsertRaw(string name, int index, byte tag, IntPtr dataPtr, int dataLen)
    {
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_list_insert_element(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    index,
                    tag,
                    dataPtr,
                    dataLen);
            }
        }

        ThrowOnArrayElementStatus(status, name, index);
    }

    /// <summary>
    /// Encode the fixed-width array/list wire format without an <c>unmanaged</c>
    /// constraint (the constrained <see cref="EncodeArrayValuePayload{T}"/>'s twin,
    /// for the shim's unconstrained element type). A <c>null</c> array encodes as a
    /// <c>-1</c> null-collection count.
    /// </summary>
    private static byte[] EncodeValuePayloadUnconstrained<T>(T[]? value)
    {
        if (value == null)
        {
            byte[] nullPayload = new byte[4];
            System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(nullPayload, -1);
            return nullPayload;
        }

        int size = Unsafe.SizeOf<T>();
        byte[] payload = new byte[4 + (size * value.Length)];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, value.Length);
        Span<byte> cursor = payload.AsSpan(4);
        for (int i = 0; i < value.Length; i++)
        {
            Unsafe.WriteUnaligned(ref MemoryMarshal.GetReference(cursor), value[i]);
            cursor = cursor.Slice(size);
        }

        return payload;
    }

    internal virtual ulong CollectionVersion(string name) => FetchDynamicFieldVersion(name);

    internal virtual int DictionaryCount(string name, byte keyTag, byte valueTag)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        int count;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_dictionary_get_count(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    keyTag,
                    valueTag,
                    out count);
            }
        }
        ThrowOnHashCollectionStatus(status, name, "Dictionary");
        return count;
    }

    internal virtual bool DictionaryTryGet(
        string name,
        byte keyTag,
        byte valueTag,
        byte[] key,
        out byte[] value)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* keyPtr = key)
            {
                StatusCode status = NativeMethods.acacia_script_dictionary_try_get(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    keyTag,
                    valueTag,
                    (IntPtr)keyPtr,
                    key.Length,
                    IntPtr.Zero,
                    0,
                    out int required,
                    out byte found);
                ThrowOnHashCollectionStatus(status, name, "Dictionary");
                if (found == 0)
                {
                    value = System.Array.Empty<byte>();
                    return false;
                }

                value = new byte[required];
                fixed (byte* valuePtr = value)
                {
                    status = NativeMethods.acacia_script_dictionary_try_get(
                        Entity.Inner,
                        new ScriptTypeId { Id = ScriptTypeId },
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        keyTag,
                        valueTag,
                        (IntPtr)keyPtr,
                        key.Length,
                        (IntPtr)valuePtr,
                        value.Length,
                        out required,
                        out found);
                }
                ThrowOnHashCollectionStatus(status, name, "Dictionary");
                if (found == 0)
                {
                    value = System.Array.Empty<byte>();
                    return false;
                }
                return true;
            }
        }
    }

    internal virtual DictionaryWriteResult DictionaryUpsert(
        string name,
        byte keyTag,
        byte valueTag,
        byte[] key,
        byte[] value,
        bool addOnly)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        byte inserted;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* keyPtr = key)
            fixed (byte* valuePtr = value)
            {
                status = NativeMethods.acacia_script_dictionary_upsert(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    keyTag,
                    valueTag,
                    (IntPtr)keyPtr,
                    key.Length,
                    (IntPtr)valuePtr,
                    value.Length,
                    (byte)(addOnly ? 1 : 0),
                    out inserted);
            }
        }

        if (status == StatusCode.AlreadyExists)
            return DictionaryWriteResult.AlreadyExists;
        ThrowOnHashCollectionStatus(status, name, "Dictionary");
        return inserted != 0 ? DictionaryWriteResult.Inserted : DictionaryWriteResult.Replaced;
    }

    internal virtual bool DictionaryRemove(string name, byte keyTag, byte valueTag, byte[] key)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        byte removed;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            fixed (byte* keyPtr = key)
            {
                status = NativeMethods.acacia_script_dictionary_remove(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    keyTag,
                    valueTag,
                    (IntPtr)keyPtr,
                    key.Length,
                    out removed);
            }
        }
        ThrowOnHashCollectionStatus(status, name, "Dictionary");
        return removed != 0;
    }

    internal virtual (byte[] Key, byte[] Value) DictionaryEntry(
        string name,
        byte keyTag,
        byte valueTag,
        int index)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                StatusCode status = NativeMethods.acacia_script_dictionary_get_entry(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    keyTag,
                    valueTag,
                    index,
                    IntPtr.Zero,
                    0,
                    out int keyLength,
                    IntPtr.Zero,
                    0,
                    out int valueLength);
                ThrowOnHashCollectionStatus(status, name, "Dictionary");

                byte[] key = new byte[keyLength];
                byte[] value = new byte[valueLength];
                fixed (byte* keyPtr = key)
                fixed (byte* valuePtr = value)
                {
                    status = NativeMethods.acacia_script_dictionary_get_entry(
                        Entity.Inner,
                        new ScriptTypeId { Id = ScriptTypeId },
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        keyTag,
                        valueTag,
                        index,
                        (IntPtr)keyPtr,
                        key.Length,
                        out keyLength,
                        (IntPtr)valuePtr,
                        value.Length,
                        out valueLength);
                }
                ThrowOnHashCollectionStatus(status, name, "Dictionary");
                return (key, value);
            }
        }
    }

    internal virtual void DictionaryClear(string name, byte keyTag, byte valueTag)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_dictionary_clear(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    keyTag,
                    valueTag);
            }
        }
        ThrowOnHashCollectionStatus(status, name, "Dictionary");
    }

    internal virtual int HashSetCount(string name, byte elementTag)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        int count;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_hash_set_get_count(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    elementTag,
                    out count);
            }
        }
        ThrowOnHashCollectionStatus(status, name, "HashSet");
        return count;
    }

    internal virtual bool HashSetContains(string name, byte elementTag, byte[] element)
        => HashSetMembership(name, elementTag, element, NativeMethods.acacia_script_hash_set_contains);

    internal virtual bool HashSetAdd(string name, byte elementTag, byte[] element)
        => HashSetMembership(name, elementTag, element, NativeMethods.acacia_script_hash_set_add);

    internal virtual bool HashSetRemove(string name, byte elementTag, byte[] element)
        => HashSetMembership(name, elementTag, element, NativeMethods.acacia_script_hash_set_remove);

    private delegate StatusCode HashSetMembershipOperation(
        Entity entity,
        ScriptTypeId typeId,
        IntPtr fieldNamePtr,
        int fieldNameLength,
        byte elementTag,
        IntPtr elementPtr,
        int elementLength,
        out byte result);

    private unsafe bool HashSetMembership(
        string name,
        byte elementTag,
        byte[] element,
        HashSetMembershipOperation operation)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        byte result;
        fixed (byte* namePtr = nameBytes)
        fixed (byte* elementPtr = element)
        {
            status = operation(
                Entity.Inner,
                new ScriptTypeId { Id = ScriptTypeId },
                (IntPtr)namePtr,
                nameBytes.Length,
                elementTag,
                (IntPtr)elementPtr,
                element.Length,
                out result);
        }
        ThrowOnHashCollectionStatus(status, name, "HashSet");
        return result != 0;
    }

    internal virtual byte[] HashSetElement(string name, byte elementTag, int index)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                StatusCode status = NativeMethods.acacia_script_hash_set_get_element(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    elementTag,
                    index,
                    IntPtr.Zero,
                    0,
                    out int required);
                ThrowOnHashCollectionStatus(status, name, "HashSet");

                byte[] element = new byte[required];
                fixed (byte* elementPtr = element)
                {
                    status = NativeMethods.acacia_script_hash_set_get_element(
                        Entity.Inner,
                        new ScriptTypeId { Id = ScriptTypeId },
                        (IntPtr)namePtr,
                        nameBytes.Length,
                        elementTag,
                        index,
                        (IntPtr)elementPtr,
                        element.Length,
                        out required);
                }
                ThrowOnHashCollectionStatus(status, name, "HashSet");
                return element;
            }
        }
    }

    internal virtual void HashSetClear(string name, byte elementTag)
    {
        RequireCollectionThread();
        byte[] nameBytes = System.Text.Encoding.UTF8.GetBytes(name);
        StatusCode status;
        unsafe
        {
            fixed (byte* namePtr = nameBytes)
            {
                status = NativeMethods.acacia_script_hash_set_clear(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)namePtr,
                    nameBytes.Length,
                    elementTag);
            }
        }
        ThrowOnHashCollectionStatus(status, name, "HashSet");
    }

    protected AcaciaScriptDictionary<TKey, TValue> CreateDictionaryShim<TKey, TValue>(
        string name,
        byte keyTag,
        byte valueTag)
        where TKey : notnull
        => new(this, name, ScriptCollectionCodec<TKey>.CreateValue(keyTag), ScriptCollectionCodec<TValue>.CreateValue(valueTag));

    protected AcaciaScriptDictionary<TKey, TValue> CreateAggregateDictionaryShim<TKey, TValue>(
        string name,
        byte keyTag,
        byte valueTag,
        Func<TKey, byte[]>? keyEncode,
        Func<byte[], TKey>? keyDecode,
        Func<TValue, byte[]>? valueEncode,
        Func<byte[], TValue>? valueDecode)
        where TKey : notnull
        => new(
            this,
            name,
            CreateCollectionRoleCodec(keyTag, keyEncode, keyDecode, isHashRole: true),
            CreateCollectionRoleCodec(valueTag, valueEncode, valueDecode, isHashRole: false));

    protected AcaciaScriptDictionary<TKey, TValue> CreateAssetRefDictionaryShim<TKey, TValue>(
        string name,
        byte keyTag)
        where TKey : notnull
        => new(
            this,
            name,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(17, GuidToAssetRef<TValue>, AssetRefToGuid<TValue>));

    protected AcaciaScriptDictionary<TKey, TValue> CreateNodeRefDictionaryShim<TKey, TValue>(
        string name,
        byte keyTag)
        where TKey : notnull
        where TValue : Node
        => new(
            this,
            name,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveNodeElement<TValue>, ExtractNodeElement));

    protected AcaciaScriptDictionary<TKey, TValue> CreateComponentRefDictionaryShim<TKey, TValue>(
        string name,
        byte keyTag)
        where TKey : notnull
        where TValue : Component
        => new(
            this,
            name,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveComponentElement<TValue>, ExtractComponentElement));

    protected AcaciaScriptHashSet<T> CreateHashSetShim<T>(string name, byte elementTag)
        => new(this, name, ScriptCollectionCodec<T>.CreateValue(elementTag));

    protected AcaciaScriptHashSet<T> CreateAggregateHashSetShim<T>(
        string name,
        Func<T, byte[]> encode,
        Func<byte[], T> decode)
        => new(
            this,
            name,
            ScriptCollectionCodec<T>.CreateAggregate(
                encode,
                decode,
                requireResolvedHashReferences: true));

    protected AcaciaScriptHashSet<T> CreateAssetRefHashSetShim<T>(string name)
        => new(this, name, ScriptCollectionCodec<T>.CreateReference(17, GuidToAssetRef<T>, AssetRefToGuid<T>));

    protected AcaciaScriptHashSet<T> CreateNodeRefHashSetShim<T>(string name) where T : Node
        => new(
            this,
            name,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveNodeElement<T>,
                ExtractNodeElement,
                requireResolvedHashReferences: true));

    protected AcaciaScriptHashSet<T> CreateComponentRefHashSetShim<T>(string name) where T : Component
        => new(
            this,
            name,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveComponentElement<T>,
                ExtractComponentElement,
                requireResolvedHashReferences: true));

    protected void WriteWholeDictionaryValue<TKey, TValue>(
        string name,
        byte keyTag,
        byte valueTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value)
        where TKey : notnull
        => WriteWholeDictionary(
            name,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateValue(valueTag));

    protected void WriteWholeAggregateDictionary<TKey, TValue>(
        string name,
        byte keyTag,
        byte valueTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        Func<TKey, byte[]>? keyEncode,
        Func<byte[], TKey>? keyDecode,
        Func<TValue, byte[]>? valueEncode,
        Func<byte[], TValue>? valueDecode)
        where TKey : notnull
        => WriteWholeDictionary(
            name,
            value,
            CreateCollectionRoleCodec(keyTag, keyEncode, keyDecode, isHashRole: true),
            CreateCollectionRoleCodec(valueTag, valueEncode, valueDecode, isHashRole: false));

    protected void WriteWholeDictionaryAssetRefs<TKey, TValue>(
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value)
        where TKey : notnull
        => WriteWholeDictionary(
            name,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(17, GuidToAssetRef<TValue>, AssetRefToGuid<TValue>));

    protected void WriteWholeDictionaryNodeRefs<TKey, TValue>(
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value)
        where TKey : notnull
        where TValue : Node
        => WriteWholeDictionary(
            name,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveNodeElement<TValue>, ExtractNodeElement));

    protected void WriteWholeDictionaryComponentRefs<TKey, TValue>(
        string name,
        byte keyTag,
        System.Collections.Generic.Dictionary<TKey, TValue>? value)
        where TKey : notnull
        where TValue : Component
        => WriteWholeDictionary(
            name,
            value,
            ScriptCollectionCodec<TKey>.CreateValue(keyTag),
            ScriptCollectionCodec<TValue>.CreateReference(18, ResolveComponentElement<TValue>, ExtractComponentElement));

    protected void WriteWholeHashSetValue<T>(
        string name,
        byte elementTag,
        System.Collections.Generic.HashSet<T>? value)
        => WriteWholeHashSet(name, value, ScriptCollectionCodec<T>.CreateValue(elementTag));

    protected void WriteWholeAggregateHashSet<T>(
        string name,
        System.Collections.Generic.HashSet<T>? value,
        Func<T, byte[]> encode)
        => WriteWholeHashSet(
            name,
            value,
            ScriptCollectionCodec<T>.CreateAggregate(
                encode,
                _ => throw new InvalidOperationException("Whole-set aggregate encoding does not decode elements."),
                requireResolvedHashReferences: true));

    protected void WriteWholeHashSetAssetRefs<T>(string name, System.Collections.Generic.HashSet<T>? value)
        => WriteWholeHashSet(
            name,
            value,
            ScriptCollectionCodec<T>.CreateReference(17, GuidToAssetRef<T>, AssetRefToGuid<T>));

    protected void WriteWholeHashSetNodeRefs<T>(string name, System.Collections.Generic.HashSet<T>? value)
        where T : Node
        => WriteWholeHashSet(
            name,
            value,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveNodeElement<T>,
                ExtractNodeElement,
                requireResolvedHashReferences: true));

    protected void WriteWholeHashSetComponentRefs<T>(string name, System.Collections.Generic.HashSet<T>? value)
        where T : Component
        => WriteWholeHashSet(
            name,
            value,
            ScriptCollectionCodec<T>.CreateReference(
                18,
                ResolveComponentElement<T>,
                ExtractComponentElement,
                requireResolvedHashReferences: true));

    internal static ScriptCollectionCodec<T> CreateCollectionRoleCodec<T>(
        byte tag,
        Func<T, byte[]>? encode,
        Func<byte[], T>? decode,
        bool isHashRole)
    {
        if (tag == ArrayElementAggregateTag)
        {
            if (encode == null || decode == null)
                throw new InvalidOperationException("An aggregate dictionary role requires both generated codec delegates.");
            return ScriptCollectionCodec<T>.CreateAggregate(
                encode,
                decode,
                requireResolvedHashReferences: isHashRole);
        }

        if (encode != null || decode != null)
            throw new InvalidOperationException($"Non-aggregate dictionary tag {tag} cannot carry aggregate codec delegates.");
        if (tag == 17)
        {
            if (!typeof(T).IsGenericType || typeof(T).GetGenericTypeDefinition() != typeof(AssetRef<>))
            {
                throw new InvalidOperationException(
                    $"Dynamic dictionary tag 17 requires AssetRef<T>, not {typeof(T).FullName}.");
            }
            return ScriptCollectionCodec<T>.CreateReference(
                17,
                GuidToAssetRef<T>,
                AssetRefToGuid<T>);
        }
        if (tag == 18 && typeof(Node).IsAssignableFrom(typeof(T)))
        {
            return ScriptCollectionCodec<T>.CreateReference(
                18,
                id => id == Guid.Empty
                    ? default!
                    : World.TryGetNode(new NodeId(id), out Node? node) && node is T typed
                        ? typed
                        : default!,
                value => value is Node { IsAlive: true } node ? node.Id.Value : Guid.Empty,
                requireResolvedHashReferences: isHashRole);
        }
        if (tag == 18 && typeof(Component).IsAssignableFrom(typeof(T)))
        {
            System.Reflection.MethodInfo resolveMethod = typeof(AcaciaScript)
                .GetMethod(
                    nameof(ResolveComponentElement),
                    System.Reflection.BindingFlags.NonPublic | System.Reflection.BindingFlags.Static)!
                .MakeGenericMethod(typeof(T));
            var resolve = (Func<Guid, T>)resolveMethod.CreateDelegate(typeof(Func<Guid, T>));
            return ScriptCollectionCodec<T>.CreateReference(
                18,
                resolve,
                value => value is Component { IsAlive: true } component
                    ? component.Node.Id.Value
                    : Guid.Empty,
                requireResolvedHashReferences: isHashRole);
        }
        return ScriptCollectionCodec<T>.CreateValue(tag);
    }

    internal static ScriptCollectionCodec<T> CreateReferenceAggregateCollectionRoleCodec<T>(
        AcaciaReferenceValueEncoder<T> encode,
        AcaciaReferenceAggregateDecoder<T> decode,
        bool isHashRole) =>
        ScriptCollectionCodec<T>.CreateReferenceAggregate(
            encode,
            decode,
            requireResolvedHashReferences: isHashRole);

    private void WriteWholeDictionary<TKey, TValue>(
        string name,
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        RequireCollectionThread();
        if (value != null)
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
        byte[] payload = EncodeDictionaryPayload(value, keyCodec, valueCodec);
        StoreDynamicFieldPayload(name, payload);
    }

    private void WriteWholeHashSet<T>(
        string name,
        System.Collections.Generic.HashSet<T>? value,
        ScriptCollectionCodec<T> codec)
    {
        RequireCollectionThread();
        if (value != null)
            ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
        byte[] payload = EncodeHashSetPayload(value, codec);
        StoreDynamicFieldPayload(name, payload);
    }

    private static byte[] EncodeDictionaryPayload<TKey, TValue>(
        System.Collections.Generic.Dictionary<TKey, TValue>? value,
        ScriptCollectionCodec<TKey> keyCodec,
        ScriptCollectionCodec<TValue> valueCodec)
        where TKey : notnull
    {
        if (value == null)
            return EncodeNullCollectionPayload();

        var normalized = new System.Collections.Generic.Dictionary<TKey, TValue>(keyCodec.Comparer);
        foreach ((TKey key, TValue itemValue) in value)
        {
            if (key is null)
                throw new ArgumentNullException(nameof(value), "Dictionary keys cannot be null.");
            normalized[key] = itemValue;
        }

        var entries = new (byte[] Key, byte[] Value)[normalized.Count];
        int length = 4;
        int index = 0;
        foreach ((TKey key, TValue itemValue) in normalized)
        {
            byte[] encodedKey = keyCodec.Encode(key);
            byte[] encodedValue = valueCodec.Encode(itemValue);
            entries[index++] = (encodedKey, encodedValue);
            length = checked(length + encodedKey.Length + encodedValue.Length);
        }

        byte[] payload = new byte[length];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, normalized.Count);
        int position = 4;
        foreach ((byte[] key, byte[] itemValue) in entries)
        {
            key.CopyTo(payload, position);
            position += key.Length;
            itemValue.CopyTo(payload, position);
            position += itemValue.Length;
        }
        return payload;
    }

    private static byte[] EncodeHashSetPayload<T>(
        System.Collections.Generic.HashSet<T>? value,
        ScriptCollectionCodec<T> codec)
    {
        if (value == null)
            return EncodeNullCollectionPayload();

        var normalized = new System.Collections.Generic.HashSet<T>(value, codec.Comparer);
        var elements = new byte[normalized.Count][];
        int length = 4;
        int index = 0;
        foreach (T element in normalized)
        {
            byte[] encoded = codec.Encode(element);
            elements[index++] = encoded;
            length = checked(length + encoded.Length);
        }

        byte[] payload = new byte[length];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, normalized.Count);
        int position = 4;
        foreach (byte[] element in elements)
        {
            element.CopyTo(payload, position);
            position += element.Length;
        }
        return payload;
    }

    private static byte[] EncodeNullCollectionPayload()
    {
        byte[] payload = new byte[4];
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, -1);
        return payload;
    }

    internal void RequireCollectionThread()
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);
    }

    private void ThrowOnHashCollectionStatus(StatusCode status, string name, string collection)
    {
        if (status == StatusCode.Ok)
            return;
        if (status == StatusCode.ComponentNotFound)
            throw new NullReferenceException(
                $"{collection} field '{name}' on script '{GetType().FullName}' is null.");
        throw EngineAccessException.ForBlobFailure(GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);
    }

    protected AggregateRootWriteBatch BeginAggregateRootWrite()
    {
        RequireCollectionThread();
        return new AggregateRootWriteBatch(this);
    }

    protected void CommitAggregateRootWrite(AggregateRootWriteBatch batch)
    {
        ArgumentNullException.ThrowIfNull(batch);
        RequireCollectionThread();
        if (!batch.IsOwnedBy(this))
            throw new InvalidOperationException("An aggregate-root batch can only be committed by its owning script instance.");

        if (batch.RequiresReferenceMutation)
        {
            ScriptReferenceCapturedMutation mutation = batch.FinishReferenceMutation();
            _ = ScriptReferenceRuntime.SubmitCapturedMutation(this, mutation);
            return;
        }

        byte[] transaction = batch.Finish();
        unsafe
        {
            fixed (byte* transactionPtr = transaction)
            {
                StatusCode status = NativeMethods.acacia_script_commit_aggregate_root_fields(
                    Entity.Inner,
                    new ScriptTypeId { Id = ScriptTypeId },
                    (IntPtr)transactionPtr,
                    transaction.Length);
                if (status != StatusCode.Ok)
                    throw EngineAccessException.ForBlobFailure(
                        GetType(), Entity.Inner.Bits, CachedScriptTypeId, status);
            }
        }
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public sealed class AggregateRootWriteBatch
    {
        private const byte FixedStorage = 0;
        private const byte DynamicStorage = 1;
        private const byte FixedKind = byte.MaxValue;
        private const byte ScalarKind = 0;
        private const byte ArrayKind = 1;
        private const byte ListKind = 2;
        private const byte DictionaryKind = 3;
        private const byte SetKind = 4;

        private readonly System.Collections.Generic.List<Entry> _entries = new();
        private readonly System.Collections.Generic.HashSet<string> _names = new(StringComparer.Ordinal);
        private bool _finished;

        internal AggregateRootWriteBatch(AcaciaScript owner)
        {
            _scriptOwner = owner;
        }

        internal AggregateRootWriteBatch(IAcaciaReferenceObject owner)
        {
            _referenceOwner = owner;
        }

        private readonly AcaciaScript? _scriptOwner;
        private readonly IAcaciaReferenceObject? _referenceOwner;

        internal bool IsOwnedBy(AcaciaScript owner) =>
            ReferenceEquals(_scriptOwner, owner);

        internal bool IsOwnedBy(IAcaciaReferenceObject owner) =>
            ReferenceEquals(_referenceOwner, owner);

        internal bool HasSerializedReferences =>
            _entries.Any(static entry => entry.WriteReferenceReplacement is not null);

        internal bool RequiresReferenceMutation =>
            _referenceOwner is not null || HasSerializedReferences;

        public void StageValue<T>(string name, int offset, byte tag, T value)
            => StageFixed(name, offset, tag, ScriptCollectionCodec<T>.CreateValue(tag).Encode(value));

        public void StageAssetRef<TAsset>(string name, int offset, AssetRef<TAsset> value)
            where TAsset : Asset
            => StageFixed(name, offset, 17, EncodeGuid(value.Id.Value));

        public void StageNodeRef<TNode>(string name, int offset, TNode? value)
            where TNode : Node
            => StageFixed(
                name,
                offset,
                18,
                EncodeGuid(value is { IsAlive: true } ? value.Id.Value : Guid.Empty));

        public void StageComponentRef<TComponent>(string name, int offset, TComponent? value)
            where TComponent : Component
            => StageFixed(
                name,
                offset,
                18,
                EncodeGuid(value is { IsAlive: true } ? value.Node.Id.Value : Guid.Empty));

        public void StageSerializedReference<T>(string name, int offset, T? value)
            where T : class
        {
            RequireSerializedReferenceValue(value, name);
            Add(new Entry(
                FixedStorage,
                FixedKind,
                ScriptReferenceWireEncoding.FixedTagReferenceRid,
                0,
                0,
                checked((ushort)offset),
                name,
                Array.Empty<byte>(),
                writer => writer.WriteReference(value)));
        }

        public void StageArraySerializedReferences<T>(string name, T[]? value)
            where T : class
        {
            T[]? snapshot = value?.ToArray();
            ValidateSerializedReferenceSequence(snapshot, name);
            StageDynamicReference(
                name,
                ArrayKind,
                elementTag: ScriptReferenceWireEncoding.FixedTagReferenceRid,
                keyTag: 0,
                valueTag: 0,
                writer => WriteSerializedReferenceSequence(writer, snapshot));
        }

        public void StageListSerializedReferences<T>(
            string name,
            System.Collections.Generic.List<T>? value)
            where T : class
        {
            T[]? snapshot = value?.ToArray();
            ValidateSerializedReferenceSequence(snapshot, name);
            StageDynamicReference(
                name,
                ListKind,
                elementTag: ScriptReferenceWireEncoding.FixedTagReferenceRid,
                keyTag: 0,
                valueTag: 0,
                writer => WriteSerializedReferenceSequence(writer, snapshot));
        }

        public void StageDictionarySerializedReferences<TKey, TValue>(
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value,
            Func<TKey, byte[]>? keyEncode,
            Func<byte[], TKey>? keyDecode)
            where TKey : notnull
            where TValue : class
        {
            ScriptCollectionCodec<TKey> keyCodec = CreateSerializedReferenceKeyCodec(
                keyTag,
                keyEncode,
                keyDecode);
            SerializedReferenceDictionaryEntry<TValue>[]? snapshot = null;
            if (value is not null)
            {
                ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
                var entries = new System.Collections.Generic.List<SerializedReferenceDictionaryEntry<TValue>>(
                    value.Count);
                foreach ((TKey key, TValue itemValue) in value)
                {
                    if (key is null)
                        throw new ArgumentNullException(nameof(value), "Dictionary keys cannot be null.");
                    RequireSerializedReferenceValue(itemValue, name);
                    entries.Add(new SerializedReferenceDictionaryEntry<TValue>(
                        keyCodec.Encode(key),
                        itemValue));
                }
                entries.Sort(static (left, right) =>
                    left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
                for (int left = 0; left < entries.Count; left++)
                {
                    for (int right = left + 1; right < entries.Count; right++)
                    {
                        if (keyCodec.WireEquals(
                                entries[left].EncodedKey,
                                entries[right].EncodedKey))
                        {
                            throw new InvalidOperationException(
                                $"Dictionary field '{name}' contains duplicate serialized keys.");
                        }
                    }
                }
                snapshot = entries.ToArray();
            }

            StageDynamicReference(
                name,
                DictionaryKind,
                elementTag: 0,
                keyTag,
                valueTag: ScriptReferenceWireEncoding.FixedTagReferenceRid,
                writer => WriteSerializedReferenceDictionary(writer, snapshot));
        }

        public void StageHashSetSerializedReferences<T>(
            string name,
            System.Collections.Generic.HashSet<T>? value)
            where T : class
        {
            T[]? snapshot = null;
            if (value is not null)
            {
                ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
                ScriptCollectionCodec<T> codec = ScriptCollectionCodec<T>.CreateReferenceRid();
                var normalized = new System.Collections.Generic.HashSet<T>(codec.Comparer);
                foreach (T item in value)
                {
                    RequireSerializedReferenceValue(item, name);
                    _ = normalized.Add(item);
                }
                snapshot = OrderSerializedReferenceSet(normalized);
            }

            StageDynamicReference(
                name,
                SetKind,
                elementTag: ScriptReferenceWireEncoding.FixedTagReferenceRid,
                keyTag: 0,
                valueTag: 0,
                writer => WriteSerializedReferenceSequence(writer, snapshot));
        }

        public void StageString(string name, string? value)
            => StageDynamic(name, ScalarKind, 0, 0, 13, EncodeStringPayload(value));

        public void StageArrayValue<T>(string name, byte elementTag, T[]? value)
            where T : unmanaged
            => StageDynamic(name, ArrayKind, elementTag, 0, 0, EncodeArrayValuePayload(value));

        public void StageArrayStrings(string name, string[]? value)
            => StageDynamic(name, ArrayKind, 13, 0, 0, EncodeStringArrayPayload(value));

        public void StageArrayAssetRefs<TAsset>(string name, AssetRef<TAsset>[]? value)
            where TAsset : Asset
            => StageDynamic(
                name,
                ArrayKind,
                17,
                0,
                0,
                EncodeGuidSequence(value, item => item.Id.Value));

        public void StageArrayNodeRefs<TNode>(string name, TNode[]? value)
            where TNode : Node
            => StageDynamic(name, ArrayKind, 18, 0, 0, EncodeGuidSequence(value, ExtractNodeElement));

        public void StageArrayComponentRefs<TComponent>(string name, TComponent[]? value)
            where TComponent : Component
            => StageDynamic(name, ArrayKind, 18, 0, 0, EncodeGuidSequence(value, ExtractComponentElement));

        public void StageArrayAggregate<T>(string name, T[]? value, Func<T, byte[]> encode)
            => StageDynamic(name, ArrayKind, 19, 0, 0, EncodeAggregateSequence(value, encode));

        public void StageArrayReferenceAggregate<T>(
            string name,
            T[]? value,
            AcaciaReferenceValueEncoder<T> encode,
            AcaciaReferenceAggregateDecoder<T> decode)
        {
            T[]? snapshot = value?.ToArray();
            ScriptCollectionCodec<T> codec =
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false);
            StageDynamicReference(
                name,
                ArrayKind,
                elementTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
                keyTag: 0,
                valueTag: 0,
                writer => WriteCollectionSequence(writer, snapshot, codec));
        }

        public void StageListValue<T>(
            string name,
            byte elementTag,
            System.Collections.Generic.List<T>? value)
            => StageDynamic(
                name,
                ListKind,
                elementTag,
                0,
                0,
                EncodeValuePayloadUnconstrained(value?.ToArray()));

        public void StageListStrings(string name, System.Collections.Generic.List<string>? value)
            => StageDynamic(name, ListKind, 13, 0, 0, EncodeStringArrayPayload(value?.ToArray()));

        public void StageListAssetRefs<T>(string name, System.Collections.Generic.List<T>? value)
            => StageDynamic(name, ListKind, 17, 0, 0, EncodeGuidListPayload(value, AssetRefToGuid<T>));

        public void StageListNodeRefs<T>(string name, System.Collections.Generic.List<T>? value)
            where T : Node
            => StageDynamic(name, ListKind, 18, 0, 0, EncodeGuidListPayload(value, ExtractNodeElement));

        public void StageListComponentRefs<T>(string name, System.Collections.Generic.List<T>? value)
            where T : Component
            => StageDynamic(name, ListKind, 18, 0, 0, EncodeGuidListPayload(value, ExtractComponentElement));

        public void StageListAggregate<T>(
            string name,
            System.Collections.Generic.List<T>? value,
            Func<T, byte[]> encode)
            => StageDynamic(name, ListKind, 19, 0, 0, EncodeAggregateSequence(value, encode));

        public void StageListReferenceAggregate<T>(
            string name,
            System.Collections.Generic.List<T>? value,
            AcaciaReferenceValueEncoder<T> encode,
            AcaciaReferenceAggregateDecoder<T> decode)
        {
            T[]? snapshot = value?.ToArray();
            ScriptCollectionCodec<T> codec =
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: false);
            StageDynamicReference(
                name,
                ListKind,
                elementTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
                keyTag: 0,
                valueTag: 0,
                writer => WriteCollectionSequence(writer, snapshot, codec));
        }

        public void StageDictionaryValue<TKey, TValue>(
            string name,
            byte keyTag,
            byte valueTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value)
            where TKey : notnull
            => StageDictionary(
                name,
                keyTag,
                valueTag,
                value,
                ScriptCollectionCodec<TKey>.CreateValue(keyTag),
                ScriptCollectionCodec<TValue>.CreateValue(valueTag));

        public void StageDictionaryAssetRefs<TKey, TValue>(
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value)
            where TKey : notnull
            => StageDictionary(
                name,
                keyTag,
                17,
                value,
                ScriptCollectionCodec<TKey>.CreateValue(keyTag),
                ScriptCollectionCodec<TValue>.CreateReference(17, GuidToAssetRef<TValue>, AssetRefToGuid<TValue>));

        public void StageDictionaryNodeRefs<TKey, TValue>(
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value)
            where TKey : notnull
            where TValue : Node
            => StageDictionary(
                name,
                keyTag,
                18,
                value,
                ScriptCollectionCodec<TKey>.CreateValue(keyTag),
                ScriptCollectionCodec<TValue>.CreateReference(18, ResolveNodeElement<TValue>, ExtractNodeElement));

        public void StageDictionaryComponentRefs<TKey, TValue>(
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value)
            where TKey : notnull
            where TValue : Component
            => StageDictionary(
                name,
                keyTag,
                18,
                value,
                ScriptCollectionCodec<TKey>.CreateValue(keyTag),
                ScriptCollectionCodec<TValue>.CreateReference(18, ResolveComponentElement<TValue>, ExtractComponentElement));

        public void StageDictionaryAggregate<TKey, TValue>(
            string name,
            byte keyTag,
            byte valueTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value,
            Func<TKey, byte[]>? keyEncode,
            Func<byte[], TKey>? keyDecode,
            Func<TValue, byte[]>? valueEncode,
            Func<byte[], TValue>? valueDecode)
            where TKey : notnull
            => StageDictionary(
                name,
                keyTag,
                valueTag,
                value,
                CreateCollectionRoleCodec(keyTag, keyEncode, keyDecode, isHashRole: true),
                CreateCollectionRoleCodec(valueTag, valueEncode, valueDecode, isHashRole: false));

        public void StageDictionaryReferenceAggregate<TKey, TValue>(
            string name,
            byte keyTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value,
            Func<TKey, byte[]>? keyEncode,
            Func<byte[], TKey>? keyDecode,
            AcaciaReferenceValueEncoder<TValue> valueEncode,
            AcaciaReferenceAggregateDecoder<TValue> valueDecode)
            where TKey : notnull
        {
            ScriptCollectionCodec<TKey> keyCodec = CreateCollectionRoleCodec(
                keyTag,
                keyEncode,
                keyDecode,
                isHashRole: true);
            ScriptCollectionCodec<TValue> valueCodec =
                CreateReferenceAggregateCollectionRoleCodec(
                    valueEncode,
                    valueDecode,
                    isHashRole: false);
            SerializedReferenceDictionaryEntry<TValue>[]? snapshot = null;
            if (value is not null)
            {
                ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
                var entries = new System.Collections.Generic.List<SerializedReferenceDictionaryEntry<TValue>>(
                    value.Count);
                foreach ((TKey key, TValue itemValue) in value)
                {
                    if (key is null)
                        throw new ArgumentNullException(nameof(value), "Dictionary keys cannot be null.");
                    entries.Add(new SerializedReferenceDictionaryEntry<TValue>(
                        keyCodec.Encode(key),
                        itemValue));
                }
                entries.Sort(static (left, right) =>
                    left.EncodedKey.AsSpan().SequenceCompareTo(right.EncodedKey));
                for (int left = 0; left < entries.Count; left++)
                {
                    for (int right = left + 1; right < entries.Count; right++)
                    {
                        if (keyCodec.WireEquals(
                                entries[left].EncodedKey,
                                entries[right].EncodedKey))
                        {
                            throw new InvalidOperationException(
                                $"Dictionary field '{name}' contains duplicate serialized keys.");
                        }
                    }
                }
                snapshot = entries.ToArray();
            }

            StageDynamicReference(
                name,
                DictionaryKind,
                elementTag: 0,
                keyTag,
                valueTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
                writer => WriteReferenceAggregateDictionary(
                    writer,
                    snapshot,
                    valueCodec));
        }

        public void StageHashSetValue<T>(
            string name,
            byte elementTag,
            System.Collections.Generic.HashSet<T>? value)
            => StageHashSet(name, elementTag, value, ScriptCollectionCodec<T>.CreateValue(elementTag));

        public void StageHashSetAssetRefs<T>(string name, System.Collections.Generic.HashSet<T>? value)
            => StageHashSet(
                name,
                17,
                value,
                ScriptCollectionCodec<T>.CreateReference(17, GuidToAssetRef<T>, AssetRefToGuid<T>));

        public void StageHashSetNodeRefs<T>(string name, System.Collections.Generic.HashSet<T>? value)
            where T : Node
            => StageHashSet(
                name,
                18,
                value,
                ScriptCollectionCodec<T>.CreateReference(
                    18,
                    ResolveNodeElement<T>,
                    ExtractNodeElement,
                    requireResolvedHashReferences: true));

        public void StageHashSetComponentRefs<T>(string name, System.Collections.Generic.HashSet<T>? value)
            where T : Component
            => StageHashSet(
                name,
                18,
                value,
                ScriptCollectionCodec<T>.CreateReference(
                    18,
                    ResolveComponentElement<T>,
                    ExtractComponentElement,
                    requireResolvedHashReferences: true));

        public void StageHashSetAggregate<T>(
            string name,
            System.Collections.Generic.HashSet<T>? value,
            Func<T, byte[]> encode)
            => StageHashSet(
                name,
                19,
                value,
                ScriptCollectionCodec<T>.CreateAggregate(
                    encode,
                    _ => throw new InvalidOperationException("Aggregate-root set staging does not decode elements."),
                    requireResolvedHashReferences: true));

        public void StageHashSetReferenceAggregate<T>(
            string name,
            System.Collections.Generic.HashSet<T>? value,
            AcaciaReferenceValueEncoder<T> encode,
            AcaciaReferenceAggregateDecoder<T> decode)
        {
            T[]? snapshot = null;
            if (value is not null)
            {
                ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
                snapshot = value.ToArray();
            }
            ScriptCollectionCodec<T> codec =
                CreateReferenceAggregateCollectionRoleCodec(
                    encode,
                    decode,
                    isHashRole: true);
            StageDynamicReference(
                name,
                SetKind,
                elementTag: ScriptReferenceWireEncoding.DynamicTagAggregate,
                keyTag: 0,
                valueTag: 0,
                writer => WriteReferenceAggregateSet(writer, snapshot, codec, name));
        }

        internal ScriptReferenceCapturedMutation FinishReferenceMutation()
        {
            RequireOpen();
            if (!RequiresReferenceMutation)
            {
                throw new InvalidOperationException(
                    "An aggregate-root batch without RID-bearing leaves must use the native aggregate transaction.");
            }
            _finished = true;

            ulong entityBits;
            ulong requiredTableOwnerId;
            if (_scriptOwner is not null)
            {
                entityBits = _scriptOwner.Entity.Inner.Bits;
                requiredTableOwnerId = 0;
            }
            else
            {
                ReferenceAttachment attachment = _referenceOwner!.AcaciaReferenceAttachment;
                if (!attachment.IsAttached)
                {
                    throw new InvalidOperationException(
                        $"An aggregate-root batch requires an attached reference owner; its state is {attachment.State}.");
                }
                entityBits = attachment.EntityBits;
                requiredTableOwnerId = attachment.TableOwnerId;
            }
            var writer = new ScriptReferenceMutationWriter(entityBits, requiredTableOwnerId);
            foreach (Entry entry in _entries)
            {
                int replacementLength = entry.WriteReferenceReplacement is null
                    ? entry.Payload.Length
                    : sizeof(ulong);
                byte[] expected = _scriptOwner is not null
                    ? ScriptReferenceRuntime.ReadScriptMutationFieldBytes(
                        _scriptOwner,
                        entry.Name)
                    : entry.Storage == FixedStorage
                        ? ScriptReferenceRuntime.ReadFixedFieldBytes(
                            _referenceOwner!,
                            entry.ExpectedOffset,
                            replacementLength)
                        : ScriptReferenceRuntime.ReadDynamicFieldBytes(
                            _referenceOwner!,
                            entry.Name);
                if (entry.Storage == FixedStorage)
                {
                    if (expected.Length != replacementLength)
                    {
                        throw new InvalidOperationException(
                            $"Aggregate-root fixed field '{entry.Name}' expected {expected.Length} bytes, but its declared tag encodes {replacementLength} bytes.");
                    }
                    if (_scriptOwner is not null)
                    {
                        Span<byte> blob = _scriptOwner.GetScriptFieldBlobSpan();
                        int offset = entry.ExpectedOffset;
                        if (expected.Length == 0 ||
                            blob.Length < expected.Length ||
                            offset > blob.Length - expected.Length)
                        {
                            throw new InvalidOperationException(
                                $"Aggregate-root fixed field '{entry.Name}' declares an invalid offset {offset} for width {expected.Length} in blob length {blob.Length}.");
                        }
                        if (!blob.Slice(offset, expected.Length).SequenceEqual(expected))
                        {
                            throw new InvalidOperationException(
                                $"Aggregate-root fixed field '{entry.Name}' does not match its declared offset {offset}.");
                        }
                    }
                }

                Action<AcaciaReferenceValueWriter> writeReplacement =
                    entry.WriteReferenceReplacement ??
                    (valueWriter => valueWriter.WriteSerializedBytes(entry.Payload));
                writer.AddPatch(entry.Name, expected, writeReplacement);
            }
            return writer.Finish();
        }

        internal byte[] Finish()
        {
            RequireOpen();
            if (_scriptOwner is null)
            {
                throw new InvalidOperationException(
                    "Reference-object aggregate-root batches must use the generalized reference mutation path.");
            }
            if (HasSerializedReferences)
            {
                throw new InvalidOperationException(
                    "RID-bearing aggregate-root batches must use the generalized reference mutation path.");
            }
            _finished = true;
            int length = 12;
            var names = new byte[_entries.Count][];
            for (int index = 0; index < _entries.Count; index++)
            {
                names[index] = StrictUtf8.GetBytes(_entries[index].Name);
                length = checked(length + 16 + names[index].Length + _entries[index].Payload.Length);
            }

            byte[] transaction = new byte[length];
            "ACRW"u8.CopyTo(transaction);
            System.Buffers.Binary.BinaryPrimitives.WriteUInt16LittleEndian(transaction.AsSpan(4), 1);
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(transaction.AsSpan(8), checked((uint)_entries.Count));
            int position = 12;
            for (int index = 0; index < _entries.Count; index++)
            {
                Entry entry = _entries[index];
                byte[] name = names[index];
                Span<byte> header = transaction.AsSpan(position, 16);
                header[0] = entry.Storage;
                header[1] = entry.Kind;
                header[2] = entry.ElementOrFixedTag;
                header[3] = entry.KeyTag;
                header[4] = entry.ValueTag;
                header[5] = 0;
                System.Buffers.Binary.BinaryPrimitives.WriteUInt16LittleEndian(header.Slice(6), entry.ExpectedOffset);
                System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(header.Slice(8), checked((uint)name.Length));
                System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(header.Slice(12), checked((uint)entry.Payload.Length));
                position += 16;
                name.CopyTo(transaction, position);
                position += name.Length;
                entry.Payload.CopyTo(transaction, position);
                position += entry.Payload.Length;
            }
            return transaction;
        }

        private void StageFixed(string name, int offset, byte tag, byte[] payload)
            => Add(new Entry(
                FixedStorage,
                FixedKind,
                tag,
                0,
                0,
                checked((ushort)offset),
                name,
                payload,
                WriteReferenceReplacement: null));

        private void StageDynamic(
            string name,
            byte kind,
            byte elementTag,
            byte keyTag,
            byte valueTag,
            byte[] payload)
            => Add(new Entry(
                DynamicStorage,
                kind,
                elementTag,
                keyTag,
                valueTag,
                0,
                name,
                payload,
                WriteReferenceReplacement: null));

        private void StageDynamicReference(
            string name,
            byte kind,
            byte elementTag,
            byte keyTag,
            byte valueTag,
            Action<AcaciaReferenceValueWriter> writeReplacement)
        {
            ArgumentNullException.ThrowIfNull(writeReplacement);
            Add(new Entry(
                DynamicStorage,
                kind,
                elementTag,
                keyTag,
                valueTag,
                0,
                name,
                Array.Empty<byte>(),
                writeReplacement));
        }

        private void StageDictionary<TKey, TValue>(
            string name,
            byte keyTag,
            byte valueTag,
            System.Collections.Generic.Dictionary<TKey, TValue>? value,
            ScriptCollectionCodec<TKey> keyCodec,
            ScriptCollectionCodec<TValue> valueCodec)
            where TKey : notnull
        {
            if (value != null)
                ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
            StageDynamic(
                name,
                DictionaryKind,
                0,
                keyTag,
                valueTag,
                EncodeDictionaryPayload(value, keyCodec, valueCodec));
        }

        private void StageHashSet<T>(
            string name,
            byte elementTag,
            System.Collections.Generic.HashSet<T>? value,
            ScriptCollectionCodec<T> codec)
        {
            if (value != null)
                ScriptCollectionComparer.RequireSupported(value.Comparer, nameof(value));
            StageDynamic(name, SetKind, elementTag, 0, 0, EncodeHashSetPayload(value, codec));
        }

        private static ScriptCollectionCodec<TKey> CreateSerializedReferenceKeyCodec<TKey>(
            byte keyTag,
            Func<TKey, byte[]>? keyEncode,
            Func<byte[], TKey>? keyDecode)
            where TKey : notnull
        {
            if (keyTag == 19)
            {
                if (keyEncode is null || keyDecode is null)
                {
                    throw new InvalidOperationException(
                        "An aggregate dictionary key requires both generated codec delegates.");
                }
                return ScriptCollectionCodec<TKey>.CreateAggregate(
                    keyEncode,
                    keyDecode,
                    requireResolvedHashReferences: true);
            }
            if (keyEncode is not null || keyDecode is not null)
            {
                throw new InvalidOperationException(
                    $"Non-aggregate dictionary key tag {keyTag} cannot carry aggregate codec delegates.");
            }
            return CreateCollectionRoleCodec<TKey>(
                keyTag,
                encode: null,
                decode: null,
                isHashRole: true);
        }

        private static void WriteSerializedReferenceSequence<T>(
            AcaciaReferenceValueWriter writer,
            System.Collections.Generic.IReadOnlyList<T>? values)
            where T : class
        {
            writer.WriteUnmanaged(
                values?.Count ?? -1,
                ScriptReferenceWireEncoding.FixedTagI32);
            if (values is null)
                return;
            for (int index = 0; index < values.Count; index++)
                writer.WriteReference(values[index]);
        }

        private static void WriteCollectionSequence<T>(
            AcaciaReferenceValueWriter writer,
            System.Collections.Generic.IReadOnlyList<T>? values,
            ScriptCollectionCodec<T> codec)
        {
            writer.WriteUnmanaged(
                values?.Count ?? -1,
                ScriptReferenceWireEncoding.FixedTagI32);
            if (values is null)
                return;
            for (int index = 0; index < values.Count; index++)
                codec.WriteDetachedValue(writer, values[index]);
        }

        private static void WriteSerializedReferenceDictionary<T>(
            AcaciaReferenceValueWriter writer,
            System.Collections.Generic.IReadOnlyList<SerializedReferenceDictionaryEntry<T>>? entries)
            where T : class
        {
            writer.WriteUnmanaged(
                entries?.Count ?? -1,
                ScriptReferenceWireEncoding.FixedTagI32);
            if (entries is null)
                return;
            for (int index = 0; index < entries.Count; index++)
            {
                SerializedReferenceDictionaryEntry<T> entry = entries[index];
                writer.WriteSerializedBytes(entry.EncodedKey);
                writer.WriteReference(entry.Value);
            }
        }

        private static void WriteReferenceAggregateDictionary<T>(
            AcaciaReferenceValueWriter writer,
            System.Collections.Generic.IReadOnlyList<SerializedReferenceDictionaryEntry<T>>? entries,
            ScriptCollectionCodec<T> valueCodec)
        {
            writer.WriteUnmanaged(
                entries?.Count ?? -1,
                ScriptReferenceWireEncoding.FixedTagI32);
            if (entries is null)
                return;
            for (int index = 0; index < entries.Count; index++)
            {
                SerializedReferenceDictionaryEntry<T> entry = entries[index];
                writer.WriteSerializedBytes(entry.EncodedKey);
                valueCodec.WriteDetachedValue(writer, entry.Value!);
            }
        }

        private static void WriteReferenceAggregateSet<T>(
            AcaciaReferenceValueWriter writer,
            System.Collections.Generic.IReadOnlyList<T>? values,
            ScriptCollectionCodec<T> codec,
            string fieldName)
        {
            if (values is null)
            {
                writer.WriteUnmanaged(-1, ScriptReferenceWireEncoding.FixedTagI32);
                return;
            }

            var encoded = new byte[values.Count][];
            for (int index = 0; index < values.Count; index++)
                encoded[index] = codec.EncodeDetachedValue(writer, values[index]);
            Array.Sort(encoded, ScriptReferenceWireEncoding.ByteArrayComparer.Instance);
            for (int index = 1; index < encoded.Length; index++)
            {
                if (codec.WireEquals(encoded[index - 1], encoded[index]))
                {
                    throw new InvalidOperationException(
                        $"HashSet field '{fieldName}' contains duplicate serialized elements.");
                }
            }
            writer.WriteUnmanaged(encoded.Length, ScriptReferenceWireEncoding.FixedTagI32);
            for (int index = 0; index < encoded.Length; index++)
                writer.WriteSerializedBytes(encoded[index]);
        }

        private static void ValidateSerializedReferenceSequence<T>(
            System.Collections.Generic.IReadOnlyList<T>? values,
            string fieldName)
            where T : class
        {
            if (values is null)
                return;
            for (int index = 0; index < values.Count; index++)
                RequireSerializedReferenceValue(values[index], fieldName);
        }

        private static void RequireSerializedReferenceValue<T>(T? value, string fieldName)
            where T : class
        {
            if (value is null)
                return;
            if (value is not IAcaciaReferenceObject reference)
            {
                throw new InvalidOperationException(
                    $"Aggregate-root field '{fieldName}' contains a reference value that was not processed by the Acacia reference weaver.");
            }
            if (reference.AcaciaReferenceAttachment.IsCollected)
            {
                throw new InvalidOperationException(
                    $"Collected RID {reference.AcaciaReferenceAttachment.ReferenceId} cannot be staged in aggregate-root field '{fieldName}'.");
            }
        }

        private static T[] OrderSerializedReferenceSet<T>(
            System.Collections.Generic.IEnumerable<T> values)
            where T : class
        {
            bool hasNull = false;
            var detached = new System.Collections.Generic.List<T>();
            var attached = new System.Collections.Generic.List<SerializedReferenceSetEntry<T>>();
            foreach (T value in values)
            {
                if (value is null)
                {
                    hasNull = true;
                    continue;
                }
                var reference = (IAcaciaReferenceObject)value;
                ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
                if (attachment.IsDetached)
                    detached.Add(value);
                else if (attachment.IsAttached)
                    attached.Add(new SerializedReferenceSetEntry<T>(value, attachment));
                else
                    throw new InvalidOperationException("A collected reference cannot be serialized in a set.");
            }
            attached.Sort(static (left, right) =>
            {
                int comparison = left.Attachment.TableOwnerId.CompareTo(right.Attachment.TableOwnerId);
                if (comparison != 0)
                    return comparison;
                comparison = left.Attachment.ReferenceId.CompareTo(right.Attachment.ReferenceId);
                if (comparison != 0)
                    return comparison;
                comparison = left.Attachment.TypeId.CompareTo(right.Attachment.TypeId);
                return comparison != 0
                    ? comparison
                    : left.Attachment.LayoutId.CompareTo(right.Attachment.LayoutId);
            });

            var ordered = new System.Collections.Generic.List<T>(
                checked((hasNull ? 1 : 0) + detached.Count + attached.Count));
            if (hasNull)
                ordered.Add(null!);
            ordered.AddRange(detached);
            foreach (SerializedReferenceSetEntry<T> entry in attached)
                ordered.Add(entry.Value);
            return ordered.ToArray();
        }

        private void Add(Entry entry)
        {
            RequireOpen();
            ArgumentException.ThrowIfNullOrWhiteSpace(entry.Name);
            _ = StrictUtf8.GetByteCount(entry.Name);
            if (entry.Name.IndexOf('\0') >= 0)
                throw new ArgumentException("Aggregate-root field names cannot contain NUL characters.", nameof(entry));
            if (!_names.Add(entry.Name))
                throw new InvalidOperationException($"Aggregate-root field '{entry.Name}' was staged more than once.");
            _entries.Add(entry);
        }

        private static byte[] EncodeGuid(Guid value)
        {
            byte[] bytes = new byte[16];
            unsafe
            {
                fixed (byte* pointer = bytes)
                    UuidConvert.ToBigEndian(value, pointer);
            }
            return bytes;
        }

        private static byte[] EncodeGuidSequence<T>(
            System.Collections.Generic.IReadOnlyList<T>? values,
            Func<T, Guid> extract)
        {
            if (values == null)
                return EncodeGuidArrayPayload(null);
            Guid[] guids = new Guid[values.Count];
            for (int index = 0; index < values.Count; index++)
                guids[index] = extract(values[index]);
            return EncodeGuidArrayPayload(guids);
        }

        private void RequireOpen()
        {
            if (_finished)
                throw new InvalidOperationException("The aggregate-root write batch is already finished.");
        }

        private readonly record struct Entry(
            byte Storage,
            byte Kind,
            byte ElementOrFixedTag,
            byte KeyTag,
            byte ValueTag,
            ushort ExpectedOffset,
            string Name,
            byte[] Payload,
            Action<AcaciaReferenceValueWriter>? WriteReferenceReplacement);

        private readonly record struct SerializedReferenceDictionaryEntry<T>(
            byte[] EncodedKey,
            T? Value);

        private readonly record struct SerializedReferenceSetEntry<T>(
            T Value,
            ReferenceAttachment Attachment)
            where T : class;
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldWriter BeginAggregateWrite() => new();

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldReader BeginAggregateRead(byte[] payload) => new(payload);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldWriter BeginAggregateReferenceWrite(
        AcaciaReferenceValueWriter writer) => new(writer);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldReader BeginAggregateReferenceRead(
        byte[] payload,
        AcaciaReferenceValueResolver resolver) => new(payload, resolver);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public sealed class AggregateFieldWriter
    {
        private readonly System.IO.MemoryStream? _body;
        private readonly System.IO.BinaryWriter? _writer;
        private readonly AcaciaReferenceValueWriter? _referenceOwner;
        private readonly AcaciaReferenceValueWriter? _referenceWriter;
        private bool _finished;

        internal AggregateFieldWriter()
        {
            _body = new System.IO.MemoryStream();
            _writer = new System.IO.BinaryWriter(_body);
        }

        internal AggregateFieldWriter(AcaciaReferenceValueWriter writer)
        {
            ArgumentNullException.ThrowIfNull(writer);
            _referenceOwner = writer;
            _referenceWriter = writer.CreateNested();
        }

        public void Write<T>(byte tag, T value)
        {
            RequireOpen();
            byte[] encoded = ScriptCollectionCodec<T>.CreateValue(tag).Encode(value);
            CanonicalizeAggregateScalar(tag, encoded);
            if (_referenceWriter is not null)
            {
                _referenceWriter.WriteSerializedBytes(encoded);
                return;
            }
            _writer!.Write(encoded);
        }

        public void WriteAssetRef<TAsset>(AssetRef<TAsset> value) where TAsset : Asset
            => WriteGuid(value.Id.Value);

        public void WriteNode<TNode>(TNode? value) where TNode : Node
        {
            if (RequiresResolvedHashReferences && value is not null && !value.IsAlive)
            {
                throw new InvalidOperationException(
                    "A dead node cannot be encoded in an aggregate hash role.");
            }
            WriteGuid(value is { IsAlive: true } ? value.Id.Value : Guid.Empty);
        }

        public void WriteComponent<TComponent>(TComponent? value) where TComponent : Component
        {
            if (RequiresResolvedHashReferences && value is not null && !value.IsAlive)
            {
                throw new InvalidOperationException(
                    "A dead component cannot be encoded in an aggregate hash role.");
            }
            WriteGuid(value is { IsAlive: true } ? value.Node.Id.Value : Guid.Empty);
        }

        public void WriteSerializedReference<T>(T? value) where T : class
        {
            RequireOpen();
            if (_referenceWriter is null)
            {
                throw new InvalidOperationException(
                    "A serialized RID aggregate leaf requires a reference-owner writer.");
            }
            _referenceWriter.WriteReference(value);
        }

        public byte[] Finish()
        {
            RequireOpen();
            if (_referenceWriter is not null)
            {
                throw new InvalidOperationException(
                    "A reference-bearing aggregate writer must be finished through FinishReference.");
            }
            _finished = true;
            _writer!.Flush();
            byte[] body = _body!.ToArray();
            byte[] payload = new byte[checked(sizeof(int) + body.Length)];
            System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, body.Length);
            body.CopyTo(payload, sizeof(int));
            _writer.Dispose();
            _body.Dispose();
            return payload;
        }

        public void FinishReference()
        {
            RequireOpen();
            if (_referenceWriter is null || _referenceOwner is null)
            {
                throw new InvalidOperationException(
                    "A byte-only aggregate writer must be finished through Finish.");
            }
            _finished = true;
            _referenceOwner.AppendNestedAggregate(_referenceWriter);
        }

        private void WriteGuid(Guid value)
        {
            RequireOpen();
            Span<byte> bytes = stackalloc byte[16];
            unsafe
            {
                fixed (byte* pointer = bytes)
                    UuidConvert.ToBigEndian(value, pointer);
            }
            if (_referenceWriter is not null)
            {
                _referenceWriter.WriteSerializedBytes(bytes);
                return;
            }
            _writer!.Write(bytes);
        }

        private void RequireOpen()
        {
            if (_finished)
                throw new InvalidOperationException("The aggregate field writer is already finished.");
        }
    }

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public sealed class AggregateFieldReader
    {
        private readonly System.IO.MemoryStream _body;
        private readonly System.IO.BinaryReader _reader;
        private readonly AcaciaReferenceValueResolver? _referenceResolver;
        private bool _finished;

        internal AggregateFieldReader(byte[] payload)
            : this(payload, referenceResolver: null)
        {
        }

        internal AggregateFieldReader(
            byte[] payload,
            AcaciaReferenceValueResolver? referenceResolver)
        {
            ArgumentNullException.ThrowIfNull(payload);
            if (payload.Length < sizeof(int))
                throw new InvalidOperationException("A dynamic aggregate element is missing its body-length prefix.");
            int bodyLength = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(payload);
            if (bodyLength < 0 || bodyLength != payload.Length - sizeof(int))
            {
                throw new InvalidOperationException(
                    $"A dynamic aggregate element declared body length {bodyLength} but supplied {payload.Length - sizeof(int)} bytes.");
            }
            _body = new System.IO.MemoryStream(payload, sizeof(int), bodyLength, writable: false);
            _reader = new System.IO.BinaryReader(_body);
            _referenceResolver = referenceResolver;
        }

        public T Read<T>(byte tag)
        {
            RequireOpen();
            int length;
            if (tag == 13)
            {
                int stringLength = ReadInt32();
                if (stringLength < -1)
                    throw new InvalidOperationException("A dynamic aggregate string has an invalid length prefix.");
                length = stringLength < 0 ? sizeof(int) : checked(sizeof(int) + stringLength);
                byte[] payload = new byte[length];
                System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(payload, stringLength);
                if (stringLength > 0)
                    ReadExactly(payload.AsSpan(sizeof(int)));
                return ScriptCollectionCodec<T>.CreateValue(tag).Decode(payload);
            }

            length = ScriptCollectionCodec<T>.FixedSizeForTag(tag);
            byte[] encoded = new byte[length];
            ReadExactly(encoded);
            RequireCanonicalAggregateScalar(tag, encoded);
            return ScriptCollectionCodec<T>.CreateValue(tag).Decode(encoded);
        }

        public AssetRef<TAsset> ReadAssetRef<TAsset>() where TAsset : Asset
            => AssetRef<TAsset>.From(ReadGuid());

        public TNode? ReadNode<TNode>() where TNode : Node
        {
            Guid id = ReadGuid();
            if (id == Guid.Empty)
                return null;
            TNode? value = World.TryGetNode(new NodeId(id), out Node? node) ? node as TNode : null;
            if (RequiresResolvedHashReferences && value == null)
            {
                throw new InvalidOperationException(
                    "An unresolved node identity cannot be decoded from an aggregate hash role.");
            }
            return value;
        }

        public TComponent? ReadComponent<TComponent>() where TComponent : Component
        {
            Guid id = ReadGuid();
            if (id == Guid.Empty)
                return null;
            TComponent? value = World.TryGetNode(new NodeId(id), out Node? node)
                && node != null
                && node.TryGet(out TComponent? component)
                ? component
                : null;
            if (RequiresResolvedHashReferences && value == null)
            {
                throw new InvalidOperationException(
                    "An unresolved component identity cannot be decoded from an aggregate hash role.");
            }
            return value;
        }

        public T? ReadSerializedReference<T>(string aggregatePath) where T : class
        {
            RequireOpen();
            ArgumentException.ThrowIfNullOrWhiteSpace(aggregatePath);
            if (_referenceResolver is null)
            {
                throw new InvalidOperationException(
                    "A serialized RID aggregate leaf requires a reference-owner resolver.");
            }

            Span<byte> bytes = stackalloc byte[sizeof(ulong)];
            ReadExactly(bytes);
            ulong referenceId = System.Buffers.Binary.BinaryPrimitives.ReadUInt64LittleEndian(bytes);
            if (referenceId > ReferenceAttachment.MaxReferenceId)
            {
                throw new InvalidOperationException(
                    $"A serialized RID aggregate leaf contains invalid RID {referenceId}.");
            }
            object? resolved = _referenceResolver(aggregatePath, referenceId);
            if (resolved is null)
                return null;
            if (resolved is T typed)
                return typed;
            throw new InvalidOperationException(
                $"Native reference contract validation returned an object incompatible with aggregate leaf '{aggregatePath}'.");
        }

        public void Finish()
        {
            RequireOpen();
            if (_body.Position != _body.Length)
            {
                throw new InvalidOperationException(
                    $"A dynamic aggregate decoder left {_body.Length - _body.Position} trailing body bytes.");
            }
            _finished = true;
            _reader.Dispose();
            _body.Dispose();
        }

        private Guid ReadGuid()
        {
            RequireOpen();
            Span<byte> bytes = stackalloc byte[16];
            ReadExactly(bytes);
            unsafe
            {
                fixed (byte* pointer = bytes)
                    return UuidConvert.FromBigEndian(pointer);
            }
        }

        private int ReadInt32()
        {
            Span<byte> bytes = stackalloc byte[sizeof(int)];
            ReadExactly(bytes);
            return System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(bytes);
        }

        private void ReadExactly(Span<byte> destination)
        {
            int offset = 0;
            while (offset < destination.Length)
            {
                int read = _reader.Read(destination.Slice(offset));
                if (read == 0)
                    throw new InvalidOperationException("A dynamic aggregate element ended before all declared leaves were decoded.");
                offset += read;
            }
        }

        private void RequireOpen()
        {
            if (_finished)
                throw new InvalidOperationException("The aggregate field reader is already finished.");
        }
    }

    private static void CanonicalizeAggregateScalar(byte tag, Span<byte> encoded)
    {
        if (tag == 3)
        {
            double value = System.Buffers.Binary.BinaryPrimitives.ReadDoubleLittleEndian(encoded);
            value = value == 0d
                ? 0d
                : double.IsNaN(value)
                    ? BitConverter.Int64BitsToDouble(unchecked((long)0x7ff8_0000_0000_0000UL))
                    : value;
            System.Buffers.Binary.BinaryPrimitives.WriteDoubleLittleEndian(encoded, value);
            return;
        }

        int laneCount = tag switch
        {
            0 => 1,
            8 => 2,
            9 => 3,
            10 or 11 => 4,
            _ => 0,
        };
        for (int lane = 0; lane < laneCount; lane++)
        {
            Span<byte> laneBytes = encoded.Slice(lane * sizeof(float), sizeof(float));
            float value = System.Buffers.Binary.BinaryPrimitives.ReadSingleLittleEndian(laneBytes);
            value = value == 0f
                ? 0f
                : float.IsNaN(value)
                    ? BitConverter.Int32BitsToSingle(unchecked((int)0x7fc0_0000U))
                    : value;
            System.Buffers.Binary.BinaryPrimitives.WriteSingleLittleEndian(laneBytes, value);
        }
    }

    private static void RequireCanonicalAggregateScalar(byte tag, ReadOnlySpan<byte> encoded)
    {
        if (tag == 2)
        {
            if (encoded[0] > 1)
                throw new InvalidOperationException("A dynamic aggregate boolean is not canonically encoded.");
            return;
        }

        if (tag == 3)
        {
            long bits = System.Buffers.Binary.BinaryPrimitives.ReadInt64LittleEndian(encoded);
            double value = BitConverter.Int64BitsToDouble(bits);
            long canonical = value == 0d
                ? 0
                : double.IsNaN(value)
                    ? unchecked((long)0x7ff8_0000_0000_0000UL)
                    : bits;
            if (bits != canonical)
                throw new InvalidOperationException("A dynamic aggregate double is not canonically encoded.");
            return;
        }

        int laneCount = tag switch
        {
            0 => 1,
            8 => 2,
            9 => 3,
            10 or 11 => 4,
            _ => 0,
        };
        for (int lane = 0; lane < laneCount; lane++)
        {
            int bits = System.Buffers.Binary.BinaryPrimitives.ReadInt32LittleEndian(
                encoded.Slice(lane * sizeof(float), sizeof(float)));
            float value = BitConverter.Int32BitsToSingle(bits);
            int canonical = value == 0f
                ? 0
                : float.IsNaN(value)
                    ? unchecked((int)0x7fc0_0000U)
                    : bits;
            if (bits != canonical)
                throw new InvalidOperationException("A dynamic aggregate float lane is not canonically encoded.");
        }
    }

    /// <summary>
    /// The script currently executing a lifecycle callback (Awake, Start,
    /// Update, FixedUpdate, LateUpdate). Set by <see cref="ScriptBridge"/>
    /// before each callback and cleared after, so ambient APIs can resolve
    /// the calling script's entity.
    /// </summary>
    [ThreadStatic]
    internal static AcaciaScript? Current;

    // -----------------------------------------------------------------
    // Async cancellation tokens (Phase 5)
    // -----------------------------------------------------------------

    private CancellationTokenSource _destroyCts = new();
    private CancellationTokenSource? _disableCts;

    /// <summary>
    /// Cancelled just before <c>OnDestroy()</c> fires. Use this to bind
    /// long-running async operations to the lifetime of this behaviour.
    /// </summary>
    public CancellationToken Destroyed => _destroyCts.Token;

    /// <summary>
    /// Cancelled on <c>OnDisable()</c>, reset on <c>OnEnable()</c>. Use this
    /// for async work that should stop when the behaviour is disabled.
    /// </summary>
    public CancellationToken Disabled =>
        _disableCts?.Token ?? CancellationToken.None;

    /// <summary>Cancel the destroy token. Called by ScriptBridge before OnDestroy.</summary>
    internal void CancelDestroy()
    {
        _destroyCts.Cancel();
    }

    /// <summary>Cancel the disable token. Called by ScriptBridge before OnDisable.</summary>
    internal void CancelDisable()
    {
        _disableCts?.Cancel();
    }

    /// <summary>Reset the disable token source. Called by ScriptBridge before OnEnable.</summary>
    internal void ResetDisableToken()
    {
        _disableCts?.Dispose();
        _disableCts = new CancellationTokenSource();
    }

    internal void BindDimensionalTransform(Entity entity)
    {
        if (this is AcaciaScript3D script3D)
        {
            if (!ComponentRegistry.TryGet<Transform3D>(entity, out var transform3D))
                throw new InvalidOperationException(
                    $"Script {GetType().FullName} requires Transform3D, but its node does not have one.");
            script3D.Transform3D = transform3D!;
        }

        if (this is AcaciaScript2D script2D)
        {
            if (!ComponentRegistry.TryGet<Transform2D>(entity, out var transform2D))
                throw new InvalidOperationException(
                    $"Script {GetType().FullName} requires Transform2D, but its node does not have one.");
            script2D.Transform2D = transform2D!;
        }
    }

    protected AcaciaScript()
    {
        _disableCts = new CancellationTokenSource();
        Events.Track(this);
        ScriptSerializer.Track(this);
    }
}

public abstract class AcaciaScript3D : AcaciaScript, IComponent3D
{
    public Transform3D Transform3D { get; internal set; } = null!;
}

public abstract class AcaciaScript2D : AcaciaScript, IComponent2D
{
    public Transform2D Transform2D { get; internal set; } = null!;
}

/// <summary>
/// Weaver-internal read cache for one woven string field. The IL field weaver
/// adds a single private field of this type per woven string field and threads
/// it by reference into <see cref="AcaciaScript.ReadStringField"/> and
/// <see cref="AcaciaScript.WriteStringField"/>.
/// </summary>
/// <remarks>
/// It is <c>public</c> only because a woven private field on a game-assembly
/// subclass must name a type the game assembly can reference; it is never part
/// of the authored API surface and its members are engine-internal. The default
/// value (<c>HasValue == false</c>) is the correct un-cached initial state, so a
/// freshly constructed script needs no explicit initialization.
/// </remarks>
public struct ScriptStringFieldCache
{
    /// <summary>The last materialised value; valid only while <see cref="HasValue"/> is true.</summary>
    internal string? Value;

    /// <summary>The native change stamp the cached <see cref="Value"/> was materialised at.</summary>
    internal ulong Version;

    /// <summary>Whether <see cref="Value"/> and <see cref="Version"/> hold a cached read.</summary>
    internal bool HasValue;
}
