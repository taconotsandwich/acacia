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

    /// <summary>
    /// The script currently executing a lifecycle callback (Awake, Start,
    /// Update, FixedUpdate, LateUpdate). Set by <see cref="ScriptBridge"/>
    /// before each callback and cleared after, so ambient APIs such as
    /// <see cref="UI.Query(string)"/> can resolve the calling script's entity.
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
