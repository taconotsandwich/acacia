namespace Acacia.Engine;

public static partial class ScriptBridge
{
    internal static void InvokeBindAttachment(
        ulong gcHandle,
        ulong entityBits,
        ulong scriptTypeId,
        ulong attachmentIdentity,
        byte enabled,
        ScriptFixedBlob fixedBlob = default)
    {
        if (gcHandle == 0 || entityBits == 0 || scriptTypeId == 0 || attachmentIdentity == 0)
        {
            throw new ScriptDispatchFatalException(
                "Script attachment binding contains a reserved zero identity.");
        }
        if (enabled > 1)
            throw new ScriptDispatchFatalException("Script attachment enabled state is not canonical.");

        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeBindAttachment));
        PlayModeRuntime.TrackGCHandle(gcHandle);
        ulong actualTypeId = behaviour.ScriptTypeId;
        if (actualTypeId != scriptTypeId)
        {
            throw new ScriptDispatchFatalException(
                $"Script attachment type mismatch: dispatch type 0x{scriptTypeId:X}, managed type 0x{actualTypeId:X}.");
        }

        try
        {
            behaviour.BindAttachment(
                new Entity { Bits = entityBits },
                attachmentIdentity,
                enabled != 0,
                fixedBlob);
        }
        catch (ScriptDispatchFatalException)
        {
            throw;
        }
        catch (Exception error)
        {
            throw new ScriptDispatchFatalException(
                "Script attachment binding failed before lifecycle dispatch.",
                error);
        }
    }

    public static void InvokeAwake(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeAwake));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script => ((IAwake)script).Awake());
    }

    public static void InvokeEnable(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeEnable));

        BindScript(behaviour, entityBits);
        if (behaviour.TryActivateLifecycle() && behaviour is IOnEnable enable)
            InvokeAsCurrent(behaviour, enable, static script => script.OnEnable());
    }

    public static void InvokeDisable(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeDisable));

        BindScript(behaviour, entityBits);
        if (behaviour.TryDeactivateLifecycle() && behaviour is IOnDisable disable)
            InvokeAsCurrent(behaviour, disable, static script => script.OnDisable());
    }

    public static void InvokeStart(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeStart));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, behaviour, static script => ((IStart)script).Start());
    }

    internal static void InvokeUpdate(
        ulong gcHandle,
        ulong entityBits,
        float deltaTime,
        ScriptFixedBlob fixedBlob)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeUpdate));

        BindScript(behaviour, entityBits);
        behaviour.OfferFixedBlob(fixedBlob);
        Acacia.CurrentPhase = Phase.Update;
        Time.DeltaTime = deltaTime;
        InvokeAsCurrent(behaviour, behaviour, static script => ((IUpdate)script).Update());
    }

    internal static void InvokeFixedUpdate(
        ulong gcHandle,
        ulong entityBits,
        float fixedDeltaTime,
        ScriptFixedBlob fixedBlob)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeFixedUpdate));

        BindScript(behaviour, entityBits);
        behaviour.OfferFixedBlob(fixedBlob);
        Acacia.CurrentPhase = Phase.FixedUpdate;
        Time.FixedDeltaTime = fixedDeltaTime;
        InvokeAsCurrent(behaviour, behaviour, static script => ((IFixedUpdate)script).FixedUpdate());
    }

    internal static void InvokeLateUpdate(
        ulong gcHandle,
        ulong entityBits,
        float deltaTime,
        ScriptFixedBlob fixedBlob)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeLateUpdate));

        BindScript(behaviour, entityBits);
        behaviour.OfferFixedBlob(fixedBlob);
        Acacia.CurrentPhase = Phase.LateUpdate;
        Time.DeltaTime = deltaTime;
        InvokeAsCurrent(behaviour, behaviour, static script => ((ILateUpdate)script).LateUpdate());
    }

    public static void InvokeApplicationQuit(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeApplicationQuit));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(
            behaviour,
            behaviour,
            static script => ((IOnApplicationQuit)script).OnApplicationQuit());
    }

    public static void InvokeApplicationFocusGained(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeApplicationFocusGained));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(
            behaviour,
            behaviour,
            static script => ((IOnApplicationFocusGained)script).OnApplicationFocusGained());
    }

    public static void InvokeApplicationFocusLost(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeApplicationFocusLost));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(
            behaviour,
            behaviour,
            static script => ((IOnApplicationFocusLost)script).OnApplicationFocusLost());
    }

    public static void InvokeDestroy(ulong gcHandle, ulong entityBits)
    {
        AcaciaScript? behaviour = null;
        try
        {
            behaviour = RequireBehaviour(gcHandle, nameof(InvokeDestroy));
            try
            {
                BindScript(behaviour, entityBits);
            }
            finally
            {
                behaviour.DeactivateLifecycleForRelease();
            }
            if (behaviour is IOnDestroy destroy)
            {
                InvokeAsCurrent(behaviour, destroy, static script => script.OnDestroy());
            }
        }
        finally
        {
            try
            {
                behaviour?.DeferOwnerCacheEviction();
            }
            finally
            {
                PlayModeRuntime.ReleaseDispatchedGCHandle(gcHandle, behaviour);
            }
        }
    }

    internal static void InvokeEntityDestroyed(ulong entityBits)
    {
        if (entityBits == 0)
            throw new ArgumentOutOfRangeException(nameof(entityBits));

        try
        {
            ContinuationScheduler.PurgeEntity(entityBits);
        }
        finally
        {
            try
            {
                ScriptOwnerCache.EvictEntity(entityBits);
            }
            finally
            {
                NativeComponentCache.RemoveEntity(new Entity { Bits = entityBits });
            }
        }
    }

    private static void InvokeAsCurrent<TState>(
        AcaciaScript behaviour,
        TState state,
        Action<TState> callback)
    {
        AcaciaScript? previous = AcaciaScript.Current;
        AcaciaScript.Current = behaviour;
        try
        {
            callback(state);
        }
        finally
        {
            AcaciaScript.Current = previous;
        }
    }

    private static void BindScript(AcaciaScript behaviour, ulong entityBits)
    {
        if (entityBits == 0)
            return;

        var entity = new Entity { Bits = entityBits };
        ulong boundEntityBits = behaviour.Entity.Inner.Bits;
        if (boundEntityBits == 0)
        {
            behaviour.Entity = new EntityRef(entity);
            return;
        }
        if (boundEntityBits != entityBits)
        {
            throw new ScriptDispatchFatalException(
                $"Script callback entity mismatch: bound 0x{boundEntityBits:X}, dispatched 0x{entityBits:X}.");
        }
    }
}
