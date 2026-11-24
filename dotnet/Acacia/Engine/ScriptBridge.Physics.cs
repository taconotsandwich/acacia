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
        InvokeAsCurrent(
            behaviour,
            (behaviour, entityBits, otherEntityBits, kind, contacts, totalImpulse),
            static call =>
            {
                var selfEntity = new Entity { Bits = call.entityBits };
                var otherEntity = new Entity { Bits = call.otherEntityBits };
                var evt = new CollisionEvent3D(
                    Node.TryFromEntity(selfEntity) ?? call.behaviour.Node,
                    Node.TryFromEntity(otherEntity),
                    call.contacts,
                    call.totalImpulse,
                    (PhysicsEventPhase3D)call.kind);
                Events.SendTo(call.behaviour, evt);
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
        InvokeAsCurrent(
            behaviour,
            (behaviour, entityBits, otherEntityBits, kind),
            static call =>
            {
                var selfEntity = new Entity { Bits = call.entityBits };
                var otherEntity = new Entity { Bits = call.otherEntityBits };
                var evt = new TriggerEvent3D(
                    Node.TryFromEntity(selfEntity) ?? call.behaviour.Node,
                    Node.TryFromEntity(otherEntity),
                    (PhysicsEventPhase3D)call.kind);
                Events.SendTo(call.behaviour, evt);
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
        InvokeAsCurrent(
            behaviour,
            (behaviour, entityBits, otherEntityBits, kind, contacts, totalNormalImpulse, totalTangentImpulse),
            static call =>
            {
                var selfEntity = new Entity { Bits = call.entityBits };
                var otherEntity = new Entity { Bits = call.otherEntityBits };
                var evt = new CollisionEvent2D(
                    Node.TryFromEntity(selfEntity) ?? call.behaviour.Node,
                    Node.TryFromEntity(otherEntity),
                    call.contacts,
                    call.totalNormalImpulse,
                    call.totalTangentImpulse,
                    (PhysicsEventPhase2D)call.kind);
                Events.SendTo(call.behaviour, evt);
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
        InvokeAsCurrent(
            behaviour,
            (behaviour, entityBits, otherEntityBits, kind),
            static call =>
            {
                var selfEntity = new Entity { Bits = call.entityBits };
                var otherEntity = new Entity { Bits = call.otherEntityBits };
                var evt = new TriggerEvent2D(
                    Node.TryFromEntity(selfEntity) ?? call.behaviour.Node,
                    Node.TryFromEntity(otherEntity),
                    (PhysicsEventPhase2D)call.kind);
                Events.SendTo(call.behaviour, evt);
            });
    }
#endif
}
