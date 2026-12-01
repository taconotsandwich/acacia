using System.Numerics;

namespace Acacia.Engine.Particles;

/// <summary>
/// Routes unified particle events from <see cref="EngineEventDispatcher"/> to
/// <c>ParticleEventDispatcher2D</c> and <c>ParticleEventDispatcher3D</c>.
/// </summary>
internal static class ParticleEventDispatcher
{
    internal static void DispatchEngineEvent(in FfiEngineEvent evt)
    {
        switch (evt.EventId)
        {
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES2D
            case EngineEventId.ParticleDeath2D:
            case EngineEventId.ParticleCollision2D:
            case EngineEventId.ParticleFinished2D:
                Particles2D.ParticleEventDispatcher2D.DispatchEngineEvent(in evt);
                break;
#endif
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_PARTICLES3D
            case EngineEventId.ParticleDeath3D:
            case EngineEventId.ParticleCollision3D:
            case EngineEventId.ParticleFinished3D:
                Particles3D.ParticleEventDispatcher3D.DispatchEngineEvent(in evt);
                break;
#endif
            default:
                throw new InvalidOperationException($"Unknown particle engine event 0x{evt.EventId:X4}.");
        }
    }

    internal static Node? NodeOf(ulong bits) => bits == 0 ? null : Node.TryFromEntity(new Entity { Bits = bits });

    internal static Vector3 ToVector3(float x, float y, float z) => new(x, y, z);

    internal static Vector2 ToVector2(float x, float y) => new(x, y);
}
