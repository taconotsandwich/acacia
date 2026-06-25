namespace Acacia.Engine;

internal static class EntityGuards
{
    internal static bool IsAlive(Entity entity)
    {
        if (entity.Bits == 0)
            return false;
        if (EntityFrameCache.TryReadAlive(entity, out bool alive))
            return alive;

        alive = NativeMethods.acacia_entity_is_alive(entity) != 0;
        EntityFrameCache.StoreAlive(entity, alive);
        return alive;
    }

    internal static void EnsureAlive(Entity entity)
    {
        if (!IsAlive(entity))
            throw new InvalidEntityException((uint)(entity.Bits & 0xFFFFFFFF));
    }
}
