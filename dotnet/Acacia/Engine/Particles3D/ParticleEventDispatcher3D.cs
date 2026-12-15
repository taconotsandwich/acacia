using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles3D;

/// <summary>
/// Dispatches 3D particle lifecycle events decoded from <see cref="EngineEventDispatcher"/>.
/// </summary>
internal static class ParticleEventDispatcher3D
{
    internal static void DispatchEngineEvent(in FfiEngineEvent evt)
    {
        switch (evt.EventId)
        {
            case EngineEventId.ParticleDeath3D:
                Vector3 position = ParticleEventDispatcher.ToVector3(evt.F320, evt.F321, evt.F322);
                Vector3 velocity = ParticleEventDispatcher.ToVector3(evt.F323, evt.F324, evt.F325);
                float lifetime = evt.F326;
                RuntimeReferenceGuards.RequireFinite(position, nameof(ParticleDeathEvent3D.Position));
                RuntimeReferenceGuards.RequireFinite(velocity, nameof(ParticleDeathEvent3D.Velocity));
                RuntimeReferenceGuards.RequireFinite(lifetime, nameof(ParticleDeathEvent3D.Lifetime));
                if (lifetime < 0f)
                    throw new InvalidOperationException("Particle death event lifetime must be non-negative.");

                Events.Send(
                    new ParticleDeathEvent3D(
                        ParticleEventDispatcher.NodeOf(evt.SourceEntity),
                        position,
                        velocity,
                        lifetime
                    )
                );
                break;
            case EngineEventId.ParticleCollision3D:
                Vector3 hitPosition = ParticleEventDispatcher.ToVector3(evt.F320, evt.F321, evt.F322);
                Vector3 normal = ParticleEventDispatcher.ToVector3(evt.F323, evt.F324, evt.F325);
                RuntimeReferenceGuards.RequireFinite(hitPosition, nameof(ParticleCollisionEvent3D.Position));
                RuntimeReferenceGuards.RequireFinite(normal, nameof(ParticleCollisionEvent3D.Normal));

                Events.Send(
                    new ParticleCollisionEvent3D(
                        ParticleEventDispatcher.NodeOf(evt.SourceEntity),
                        hitPosition,
                        normal,
                        ParticleEventDispatcher.NodeOf(evt.TargetEntity)
                    )
                );
                break;
            case EngineEventId.ParticleFinished3D:
                Events.Send(new ParticleSystemFinishedEvent3D(ParticleEventDispatcher.NodeOf(evt.SourceEntity)));
                break;
            default:
                throw new InvalidOperationException($"Unexpected 3D particle event id 0x{evt.EventId:X4}.");
        }
    }
}
