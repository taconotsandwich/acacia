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
    // Builtin sync cached fields (Phase 4)
    // -----------------------------------------------------------------

    internal SyncTransform _syncTransform;
    internal SyncCamera _syncCamera;
    internal SyncRigidbody _syncRigidbody;
    internal uint _builtinDirtyBits;
    internal uint _builtinHasBits;
    internal bool _builtinSyncActive;

    /// <summary>
    /// Copy builtin component data from the field blob into cached fields.
    /// Called during sync-from-ecs, after Rust has written ECS data into the blob.
    /// </summary>
    internal unsafe void ReadBuiltinFromBlob(nint blobPtr, uint blobSize, uint builtinOffset)
    {
        if (builtinOffset > blobSize || blobSize - builtinOffset < BuiltinSync.Size) return;

        byte* p = (byte*)blobPtr + builtinOffset;

        _builtinHasBits = *(uint*)(p + BuiltinSync.OffsetHasBits);

        if ((_builtinHasBits & BuiltinSync.HasTransform) != 0)
            _syncTransform = *(SyncTransform*)(p + BuiltinSync.OffsetTransform);

        if ((_builtinHasBits & BuiltinSync.HasCamera) != 0)
            _syncCamera = *(SyncCamera*)(p + BuiltinSync.OffsetCamera);

        if ((_builtinHasBits & BuiltinSync.HasRigidbody) != 0)
            _syncRigidbody = *(SyncRigidbody*)(p + BuiltinSync.OffsetRigidbody);

        _builtinDirtyBits = 0;
        _builtinSyncActive = true;
    }

    /// <summary>
    /// Write dirty builtin fields back to the field blob.
    /// Called during sync-to-ecs, before Rust reads dirty bits from the blob.
    /// </summary>
    internal unsafe void WriteBuiltinToBlob(nint blobPtr, uint blobSize, uint builtinOffset)
    {
        if (!_builtinSyncActive) return;
        if (builtinOffset > blobSize || blobSize - builtinOffset < BuiltinSync.Size) return;

        byte* p = (byte*)blobPtr + builtinOffset;

        *(uint*)(p + BuiltinSync.OffsetDirtyBits) = _builtinDirtyBits;

        if ((_builtinDirtyBits & BuiltinSync.DirtyTransform) != 0)
            *(SyncTransform*)(p + BuiltinSync.OffsetTransform) = _syncTransform;

        if ((_builtinDirtyBits & BuiltinSync.DirtyCamera) != 0)
            *(SyncCamera*)(p + BuiltinSync.OffsetCamera) = _syncCamera;

        if ((_builtinDirtyBits & BuiltinSync.DirtyRigidbody) != 0)
            *(SyncRigidbody*)(p + BuiltinSync.OffsetRigidbody) = _syncRigidbody;

        _builtinSyncActive = false;
        _builtinDirtyBits = 0;
    }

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

    protected AcaciaScript()
    {
        _disableCts = new CancellationTokenSource();
        Events.Track(this);
        ScriptSerializer.Track(this);
    }
}
