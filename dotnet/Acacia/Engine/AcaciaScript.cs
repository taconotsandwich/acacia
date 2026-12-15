using System.Buffers.Binary;
using Acacia.Engine.Serialization;

namespace Acacia.Engine;

/// <summary>
/// Base class for all gameplay scripts. Implement lifecycle interfaces
/// (IAwake, IStart, IUpdate, IFixedUpdate, ILateUpdate, IOnEnable,
/// IOnDisable, IOnDestroy, IOnApplicationQuit, IOnApplicationFocusGained,
/// IOnApplicationFocusLost) for the callbacks you need.
/// </summary>
public abstract partial class AcaciaScript : Component, IEnableableComponent
{
    [ThreadStatic]
    private static int s_hashReferenceScopeDepth;
    private ulong _scriptTypeId;
    private ulong _attachmentIdentity;
    private ScriptOwnerCache? _ownerCache;
    private ScriptFixedBlob _fixedBlob;
    private bool? _lifecycleActive;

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

    internal static bool RequiresResolvedHashReferences => s_hashReferenceScopeDepth != 0;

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

    internal ulong AttachmentIdentity => _attachmentIdentity;

    protected virtual ulong WovenScriptLayoutId => 0;

    internal ulong ScriptLayoutId
    {
        get
        {
            ulong layoutId = WovenScriptLayoutId;
            if (layoutId == 0)
            {
                throw new InvalidOperationException(
                    "Script packet layout metadata is missing. Rebuild the gameplay assembly with the current Acacia Weaver.");
            }
            return layoutId;
        }
    }

    internal ScriptOwnerKey PacketOwnerKey
    {
        get
        {
            if (_attachmentIdentity == 0)
            {
                throw new InvalidOperationException(
                    "Script attachment identity is not bound. Attach the managed script instance before accessing ECS-backed fields.");
            }
            return ScriptOwnerKey.ForScript(
                Entity.Inner.Bits,
                ScriptTypeId,
                ScriptLayoutId,
                _attachmentIdentity);
        }
    }

    internal void BindAttachment(
        Entity entity,
        ulong attachmentIdentity,
        bool enabled,
        ScriptFixedBlob fixedBlob = default)
    {
        if (entity.Bits == 0)
            throw new ArgumentOutOfRangeException(nameof(entity));
        if (attachmentIdentity == 0)
            throw new ArgumentOutOfRangeException(nameof(attachmentIdentity));

        bool changed = Entity.Inner.Bits != entity.Bits ||
            _attachmentIdentity != attachmentIdentity;
        Entity = new EntityRef(entity);
        BindDimensionalTransform(entity);
        if (changed)
        {
            _ownerCache = null;
            _fixedBlob = default;
            _lifecycleActive = null;
        }
        _attachmentIdentity = attachmentIdentity;
        if (fixedBlob.Generation != 0)
            OfferFixedBlob(fixedBlob);
        SetManagedEnabled(enabled);
        ScriptSerializer.Track(this);
    }

    internal void UnbindAttachment()
    {
        _ownerCache = null;
        _fixedBlob = default;
        _attachmentIdentity = 0;
        _lifecycleActive = false;
        Entity = default;
        ScriptSerializer.Untrack(this);
    }

    internal ScriptOwnerCache OwnerCache
    {
        get
        {
            ScriptOwnerKey owner = PacketOwnerKey;
            if (_ownerCache is not null && _ownerCache.IsReusableFor(owner))
                return _ownerCache;
            _ownerCache = ScriptOwnerCache.For(owner);
            _ownerCache.AdoptFixedBlob(_fixedBlob);
            return _ownerCache;
        }
    }

    /// <summary>
    /// Keeps the fixed-field blob a dispatch entry carried for this attachment, so
    /// the callback's field access needs no lookup.
    /// </summary>
    internal void OfferFixedBlob(ScriptFixedBlob blob)
    {
        _fixedBlob = blob;
        _ownerCache?.AdoptFixedBlob(blob);
    }

    internal void DeferOwnerCacheEviction()
    {
        ScriptOwnerCache? cache = _ownerCache;
        _ownerCache = null;
        if (cache is not null)
            ScriptOwnerCache.DeferEviction(cache);
    }

    public bool Enabled
    {
        get => ReadEnabled();
        set => WriteEnabled(value);
    }

    private bool _unboundEnabled = true;

    internal bool ReadEnabled()
    {
        if (_attachmentIdentity == 0)
            return _unboundEnabled;
        RequirePacketFieldThread();
        unsafe
        {
            byte enabled;
            var status = NativeMethods.acacia_script_get_enabled(
                Entity.Inner, new ScriptTypeId { Id = ScriptTypeId }, _attachmentIdentity, (nint)(&enabled));
            if (status != StatusCode.Ok)
                throw new InvalidOperationException(NativeErrors.Describe("Script enable-state read failed", status));
            return RuntimeReferenceGuards.ReadBoolByte(enabled, nameof(Enabled));
        }
    }

    internal void WriteEnabled(bool value)
    {
        if (_attachmentIdentity == 0)
        {
            _unboundEnabled = value;
            return;
        }
        RequirePacketFieldThread();
        var status = NativeMethods.acacia_script_set_enabled(
            Entity.Inner,
            new ScriptTypeId { Id = ScriptTypeId },
            _attachmentIdentity,
            (byte)(value ? 1 : 0));
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Script enabled-state change failed", status));
    }

    internal void SetManagedEnabled(bool enabled) => _unboundEnabled = enabled;

    // The cached script-type id without triggering registration. The off-thread
    // guard uses it without doing registration work.
    internal ulong CachedScriptTypeId => _scriptTypeId;

    private void RequirePacketFieldThread()
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);
    }

    protected T ReadFixedField<T>(uint fieldId, int offset, int width)
        where T : unmanaged
    {
        RequirePacketFieldThread();
        return OwnerCache.ReadFixed<T>(fieldId, offset, width);
    }

    protected void WriteFixedField<T>(uint fieldId, int offset, int width, T value)
        where T : unmanaged
    {
        RequirePacketFieldThread();
        OwnerCache.WriteFixed(fieldId, offset, width, value);
    }

    protected T? ReadSerializedReferenceField<T>(
        uint fieldId,
        int offset,
        string storageName)
        where T : class
    {
        RequirePacketFieldThread();
        ScriptOwnerCache ownerCache = OwnerCache.PrepareReferenceOperationTarget();
        ReadOnlySpan<byte> blob = ownerCache.ReadFixedBytes(fieldId, offset, sizeof(ulong));
        ulong referenceId = BinaryPrimitives.ReadUInt64LittleEndian(
            blob);
        if (referenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException(
                $"Serialized reference field '{storageName}' contains invalid RID {referenceId}.");
        }

        if (!ownerCache.TryGetResolvedReference(
                fieldId,
                ScriptResolvedReferenceRole.Fixed,
                checked((uint)offset),
                out ScriptResolvedReferenceValue? resolvedValue,
                out ScriptOwnerCache resolvedCache))
        {
            if (referenceId == 0)
                return null;
            throw new InvalidDataException(
                $"FETCH omitted resolved-reference metadata for fixed field '{storageName}'.");
        }
        // The RID comes from the live blob and its resolution from the last FETCH.
        // RID slots change only through reference transactions, which reset this
        // cache, so the two can only disagree when that rule broke.
        if (resolvedValue!.Record.ReferenceId != referenceId)
        {
            throw new InvalidDataException(
                $"Resolved reference for fixed field '{storageName}' names RID " +
                $"{resolvedValue.Record.ReferenceId}, but the field holds RID {referenceId}.");
        }
        IAcaciaReferenceObject? resolved = ScriptReferenceHandleRegistry.Resolve(
            resolvedCache,
            resolvedValue,
            ScriptReferenceRuntime.Create);
        if (resolved is null)
            return null;
        if (ScriptReferenceRuntime.ReadReferenceValue(resolved) is T typed)
            return typed;
        throw new InvalidOperationException(
            $"Native reference contract validation returned a managed object incompatible with serialized field '{storageName}'.");
    }

    protected void WriteSerializedReferenceField<T>(
        uint fieldId,
        int offset,
        string storageName,
        T? value)
        where T : class
    {
        RequirePacketFieldThread();
        ScriptOwnerCache ownerCache = OwnerCache.PrepareReferenceOperationTarget();
        ReadOnlySpan<byte> blob = ownerCache.ReadFixedBytes(fieldId, offset, sizeof(ulong));
        ulong expectedPreviousReferenceId = BinaryPrimitives.ReadUInt64LittleEndian(
            blob);
        if (expectedPreviousReferenceId > ReferenceAttachment.MaxReferenceId)
        {
            throw new InvalidOperationException(
                $"Serialized reference field '{storageName}' contains invalid RID {expectedPreviousReferenceId}.");
        }
        ScriptReferenceRuntime.WriteScriptReferenceField(
            this,
            fieldId,
            offset,
            storageName,
            expectedPreviousReferenceId,
            value);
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
    // and the stored id always reflects the current packet cache. Bytes are stored
    // RFC-4122 big-endian, matching native fixed-field storage.
    // -----------------------------------------------------------------

    private Guid ReadRefFieldGuid(uint fieldId, int offset)
    {
        RequirePacketFieldThread();
        ReadOnlySpan<byte> bytes = OwnerCache.ReadFixedBytes(fieldId, offset, 16);
        return UuidConvert.FromBigEndian(bytes);
    }

    private void WriteRefFieldGuid(uint fieldId, int offset, Guid value)
    {
        RequirePacketFieldThread();
        Span<byte> bytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(value, bytes);
        OwnerCache.WriteFixedBytes(fieldId, offset, bytes);
    }

    /// <summary>
    /// Read an <see cref="AssetRef{T}"/> field from its 16-byte blob slot. An
    /// all-zero slot resolves to <see cref="AssetRef{T}.Empty"/> (asset ids are
    /// stable, so no world lookup is involved).
    /// </summary>
    protected AssetRef<T> ReadAssetRefField<T>(uint fieldId, int offset) where T : Asset
    {
        Guid id = ReadRefFieldGuid(fieldId, offset);
        return id == Guid.Empty ? AssetRef<T>.Empty : AssetRef<T>.From(id);
    }

    /// <summary>Write an <see cref="AssetRef{T}"/> field to its 16-byte blob slot.</summary>
    protected void WriteAssetRefField<T>(uint fieldId, int offset, AssetRef<T> value) where T : Asset
        => WriteRefFieldGuid(fieldId, offset, value.Id.Value);

    /// <summary>
    /// Read a node reference field from its 16-byte NodeId slot, resolving the
    /// live node through <see cref="World.TryGetNode"/>. An empty slot, a
    /// despawned target, or a dimensional-type mismatch resolves to <c>null</c>.
    /// </summary>
    protected T? ReadNodeRefField<T>(uint fieldId, int offset) where T : Node
    {
        Guid id = ReadRefFieldGuid(fieldId, offset);
        if (id == Guid.Empty)
            return null;
        return World.TryGetNode(new NodeId(id), out Node? node) ? node as T : null;
    }

    /// <summary>
    /// Write a node reference field, storing the target node's NodeId (or
    /// <see cref="Guid.Empty"/> when the node is null or no longer alive).
    /// </summary>
    protected void WriteNodeRefField(uint fieldId, int offset, Node? node)
        => WriteRefFieldGuid(fieldId, offset, node is { IsAlive: true } ? node.Id.Value : Guid.Empty);

    /// <summary>
    /// Read a component reference field. The slot stores the OWNING node's NodeId;
    /// the component is resolved via <c>node.TryGet&lt;T&gt;()</c> after the node is
    /// found. An empty slot, a despawned node, or a missing component resolves to
    /// <c>null</c>.
    /// </summary>
    protected T? ReadComponentRefField<T>(uint fieldId, int offset) where T : Component
    {
        Guid id = ReadRefFieldGuid(fieldId, offset);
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
    protected void WriteComponentRefField(uint fieldId, int offset, Component? component)
        => WriteRefFieldGuid(fieldId, offset, component is { IsAlive: true } ? component.Node.Id.Value : Guid.Empty);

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
    /// <c>protected</c> because the weaver-generated accessors live on
    /// <see cref="AcaciaScript"/> subclasses
    /// in the game assembly and invoke this through <c>this</c>. Never authored API.
    /// </remarks>
    protected string? ReadStringField(
        ref ScriptStringFieldCache cache,
        uint fieldId,
        string name)
    {
        // Thread check first, cheap and never compiled out — a woven accessor that
        // runs off the engine's script thread fails loudly before any FFI.
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        ulong version = FetchDynamicFieldVersion(fieldId);
        if (cache.HasValue && cache.Version == version)
            return cache.Value;

        // Stamp 0 is the reserved absent sentinel: an unassigned string field is
        // null (its C#-default), resolved without a second copy-out call.
        cache.Value = version == 0 ? null : MaterializeStringField(fieldId);
        cache.Version = version;
        cache.HasValue = true;
        return cache.Value;
    }

    /// <summary>
    /// Write a woven string field to native storage and refresh the per-field
    /// <paramref name="cache"/> so the just-written value reads back without
    /// re-materialising until native storage changes again.
    /// </summary>
    protected void WriteStringField(
        ref ScriptStringFieldCache cache,
        uint fieldId,
        string name,
        string? value)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);

        StoreStringField(fieldId, value);
        cache.Value = value;
        cache.Version = FetchDynamicFieldVersion(fieldId);
        cache.HasValue = true;
    }

    /// <summary>
    /// The field's current native change stamp. A non-Ok status (dead node,
    /// detached script) is a hard access failure mapped to the same
    /// <see cref="EngineAccessException"/> the blob accessors raise; an attached
    /// script with no stored value yields the reserved <c>0</c> stamp.
    /// </summary>
    private ulong FetchDynamicFieldVersion(uint fieldId)
    {
        if (!ScriptThread.IsCurrent)
            throw EngineAccessException.OffThread(GetType(), Entity.Inner.Bits, CachedScriptTypeId);
        return OwnerCache.DynamicField(fieldId).ManagedVersion;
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
