namespace Acacia.Engine;

public static partial class ScriptBridge
{
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS3D
    public static void InvokeCollision3D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind,
        ContactPoint3D[] contacts,
        float totalImpulse)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeCollision3D));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () =>
        {
            var selfEntity = new Entity { Bits = entityBits };
            var otherEntity = new Entity { Bits = otherEntityBits };
            var evt = new CollisionEvent3D(
                Node.TryFromEntity(selfEntity) ?? behaviour.Node,
                Node.TryFromEntity(otherEntity),
                contacts,
                totalImpulse,
                (PhysicsEventPhase3D)kind);
            Events.SendTo(behaviour, evt);
        });
    }

    public static void InvokeTrigger3D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeTrigger3D));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () =>
        {
            var selfEntity = new Entity { Bits = entityBits };
            var otherEntity = new Entity { Bits = otherEntityBits };
            var evt = new TriggerEvent3D(
                Node.TryFromEntity(selfEntity) ?? behaviour.Node,
                Node.TryFromEntity(otherEntity),
                (PhysicsEventPhase3D)kind);
            Events.SendTo(behaviour, evt);
        });
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PHYSICS2D
    public static void InvokeCollision2D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind,
        ContactPoint2D[] contacts,
        float totalNormalImpulse,
        float totalTangentImpulse)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeCollision2D));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () =>
        {
            var selfEntity = new Entity { Bits = entityBits };
            var otherEntity = new Entity { Bits = otherEntityBits };
            var evt = new CollisionEvent2D(
                Node.TryFromEntity(selfEntity) ?? behaviour.Node,
                Node.TryFromEntity(otherEntity),
                contacts,
                totalNormalImpulse,
                totalTangentImpulse,
                (PhysicsEventPhase2D)kind);
            Events.SendTo(behaviour, evt);
        });
    }

    public static void InvokeTrigger2D(
        ulong gcHandle,
        ulong entityBits,
        ulong otherEntityBits,
        byte kind)
    {
        AcaciaScript behaviour = RequireBehaviour(gcHandle, nameof(InvokeTrigger2D));

        BindScript(behaviour, entityBits);
        InvokeAsCurrent(behaviour, () =>
        {
            var selfEntity = new Entity { Bits = entityBits };
            var otherEntity = new Entity { Bits = otherEntityBits };
            var evt = new TriggerEvent2D(
                Node.TryFromEntity(selfEntity) ?? behaviour.Node,
                Node.TryFromEntity(otherEntity),
                (PhysicsEventPhase2D)kind);
            Events.SendTo(behaviour, evt);
        });
    }
#endif
}
