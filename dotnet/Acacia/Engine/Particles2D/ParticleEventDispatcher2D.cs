using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles2D;

/// <summary>
/// Dispatches 2D particle lifecycle events decoded from <see cref="EngineEventDispatcher"/>.
/// </summary>
internal static class ParticleEventDispatcher2D
{
    internal static void DispatchEngineEvent(in FfiEngineEvent evt)
    {
        switch (evt.EventId)
        {
            case EngineEventId.ParticleDeath2D:
                Vector2 position = ParticleEventDispatcher.ToVector2(evt.F320, evt.F321);
                Vector2 velocity = ParticleEventDispatcher.ToVector2(evt.F323, evt.F324);
                float lifetime = evt.F326;
                RuntimeReferenceGuards.RequireFinite(position, nameof(ParticleDeathEvent2D.Position));
                RuntimeReferenceGuards.RequireFinite(velocity, nameof(ParticleDeathEvent2D.Velocity));
                RuntimeReferenceGuards.RequireFinite(lifetime, nameof(ParticleDeathEvent2D.Lifetime));
                if (lifetime < 0f)
                    throw new InvalidOperationException("Particle death event lifetime must be non-negative.");

                Events.Send(
                    new ParticleDeathEvent2D(
                        ParticleEventDispatcher.NodeOf(evt.SourceEntity),
                        position,
                        velocity,
                        lifetime
                    )
                );
                break;
            case EngineEventId.ParticleCollision2D:
                Vector2 hitPosition = ParticleEventDispatcher.ToVector2(evt.F320, evt.F321);
                Vector2 normal = ParticleEventDispatcher.ToVector2(evt.F323, evt.F324);
                RuntimeReferenceGuards.RequireFinite(hitPosition, nameof(ParticleCollisionEvent2D.Position));
                RuntimeReferenceGuards.RequireFinite(normal, nameof(ParticleCollisionEvent2D.Normal));

                Events.Send(
                    new ParticleCollisionEvent2D(
                        ParticleEventDispatcher.NodeOf(evt.SourceEntity),
                        hitPosition,
                        normal,
                        ParticleEventDispatcher.NodeOf(evt.TargetEntity)
                    )
                );
                break;
            case EngineEventId.ParticleFinished2D:
                Events.Send(new ParticleSystemFinishedEvent2D(ParticleEventDispatcher.NodeOf(evt.SourceEntity)));
                break;
            default:
                throw new InvalidOperationException($"Unexpected 2D particle event id 0x{evt.EventId:X4}.");
        }
    }
}
