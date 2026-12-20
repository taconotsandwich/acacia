#nullable enable

namespace Acacia.Engine.Behavior;

internal readonly struct BehaviorOwnerIdentity
{
    private BehaviorOwnerIdentity(Type ownerType, Entity entity, ulong scriptTypeId, ulong attachmentIdentity)
    {
        OwnerType = ownerType;
        Entity = entity;
        ScriptTypeId = scriptTypeId;
        AttachmentIdentity = attachmentIdentity;
    }

    internal Type OwnerType { get; }

    internal Entity Entity { get; }

    internal ulong ScriptTypeId { get; }

    internal ulong AttachmentIdentity { get; }

    internal static BehaviorOwnerIdentity Capture(AcaciaScript owner)
    {
        ArgumentNullException.ThrowIfNull(owner);
        ScriptOwnerKey key = owner.PacketOwnerKey;
        return new BehaviorOwnerIdentity(
            owner.GetType(),
            new Entity(key.EntityBits),
            key.TypeId,
            key.TableOwnerId
        );
    }
}
