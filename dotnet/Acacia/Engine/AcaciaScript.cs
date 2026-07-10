using System.Threading;

namespace Acacia.Engine;

/// <summary>
/// Base class for all gameplay scripts. Implement lifecycle interfaces
/// (IAwake, IStart, IUpdate, IFixedUpdate, ILateUpdate, IOnEnable,
/// IOnDisable, IOnDestroy) for the callbacks you need.
/// </summary>
public abstract class AcaciaScript : Component
{
    private ulong _scriptTypeId;

    /// <summary>
    /// Cached xxHash64 of the fully qualified type name. Used by the sync
    /// system to look up ECS-backed serialized field registration without
    /// per-callback hashing.
    /// </summary>
    internal ulong ScriptTypeId
    {
        get
        {
            if (_scriptTypeId == 0 &&
                !ScriptRuntime.TryGetScriptTypeId(this, out _scriptTypeId))
            {
                throw new InvalidOperationException(
                    "Script type is not registered. Build the gameplay assembly with Acacia.SourceGenerator before using script ECS sync.");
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
    // The IL field weaver (a later commit) reads and writes this script's
    // serialized fields directly through the blob's native storage instead of
    // copy-syncing. A raw pointer into ECS component storage is only valid until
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
