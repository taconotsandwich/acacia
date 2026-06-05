namespace Acacia.Engine;

internal static class EntityGuards
{
    internal static bool IsAlive(Entity entity) =>
        entity.Bits != 0 && NativeMethods.acacia_entity_is_alive(entity) != 0;

    internal static void EnsureAlive(Entity entity)
    {
        if (!IsAlive(entity))
            throw new InvalidEntityException((uint)(entity.Bits & 0xFFFFFFFF));
    }
}
