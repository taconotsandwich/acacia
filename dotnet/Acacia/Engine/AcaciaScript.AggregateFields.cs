using Acacia.Engine.CompilerServices;

namespace Acacia.Engine;

public abstract partial class AcaciaScript
{
    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldWriter BeginAggregateWrite() => new();

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldReader BeginAggregateRead(byte[] payload) => new(payload);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldWriter BeginAggregateReferenceWrite(AcaciaReferenceValueWriter writer) => new(writer);

    [System.ComponentModel.EditorBrowsable(System.ComponentModel.EditorBrowsableState.Never)]
    public static AggregateFieldReader BeginAggregateReferenceRead(
        byte[] payload,
        AcaciaReferenceValueResolver resolver
    ) => new(payload, resolver);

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

    /// <summary>Whether the script was destroyed or released.</summary>
    internal bool IsDestroyed => _destroyCts.IsCancellationRequested;

    /// <summary>Whether the script's <c>OnEnable</c> ran and its <c>OnDisable</c> has not since.</summary>
    internal bool IsLifecycleActive => _lifecycleActive == true;

    /// <summary>
    /// Cancelled on <c>OnDisable()</c>, reset on <c>OnEnable()</c>. Use this
    /// for async work that should stop when the behaviour is disabled.
    /// </summary>
    public CancellationToken Disabled => _disableCts?.Token ?? CancellationToken.None;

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

    internal bool TryActivateLifecycle()
    {
        if (_lifecycleActive == true)
            return false;

        ResetDisableToken();
        SetManagedEnabled(true);
        _lifecycleActive = true;
        return true;
    }

    internal bool TryDeactivateLifecycle()
    {
        if (_lifecycleActive == false)
            return false;

        _lifecycleActive = false;
        try
        {
            CancelDisable();
        }
        finally
        {
            SetManagedEnabled(false);
        }
        return true;
    }

    internal void DeactivateLifecycleForRelease()
    {
        _lifecycleActive = false;
        try
        {
            CancelDestroy();
        }
        finally
        {
            try
            {
                CancelDisable();
            }
            finally
            {
                SetManagedEnabled(false);
            }
        }
    }

    internal void BindDimensionalTransform(Entity entity)
    {
        if (this is AcaciaScript3D script3D)
        {
            if (!ComponentRegistry.TryGet<Transform3D>(entity, out var transform3D))
                throw new InvalidOperationException(
                    $"Script {GetType().FullName} requires Transform3D, but its node does not have one."
                );
            script3D.Transform3D = transform3D!;
        }

        if (this is AcaciaScript2D script2D)
        {
            if (!ComponentRegistry.TryGet<Transform2D>(entity, out var transform2D))
                throw new InvalidOperationException(
                    $"Script {GetType().FullName} requires Transform2D, but its node does not have one."
                );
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
