using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles3D;

/// <summary>
/// Drains the native 3D particle event readers
/// (<c>acacia_particle_*3d_events_read</c>) and sends each event to scripts as
/// its 3D managed type.
/// </summary>
internal static class ParticleEventDispatcher3D
{
    internal static void Drain()
    {
        ParticleEventDispatcher.Drain<FfiParticleDeathEvent>(
            NativeMethods.acacia_particle_death3d_events_read, DispatchNativeDeaths, "3D death");
        ParticleEventDispatcher.Drain<FfiParticleCollisionEvent>(
            NativeMethods.acacia_particle_collision3d_events_read, DispatchNativeCollisions, "3D collision");
        ParticleEventDispatcher.Drain<FfiParticleSystemFinishedEvent>(
            NativeMethods.acacia_particle_finished3d_events_read, DispatchNativeFinished, "3D finished");
    }

    internal static void DispatchNativeDeaths(ReadOnlySpan<FfiParticleDeathEvent> events)
    {
        foreach (var native in events)
        {
            ParticleEventDispatcher.RequireDimension(native.Dimension, ParticleSystemNative.Dimension3D);
            Vector3 position = ParticleEventDispatcher.ToVector3(native.Position);
            Vector3 velocity = ParticleEventDispatcher.ToVector3(native.Velocity);
            RuntimeReferenceGuards.RequireFinite(position, nameof(ParticleDeathEvent3D.Position));
            RuntimeReferenceGuards.RequireFinite(velocity, nameof(ParticleDeathEvent3D.Velocity));
            RuntimeReferenceGuards.RequireFinite(native.Lifetime, nameof(ParticleDeathEvent3D.Lifetime));
            if (native.Lifetime < 0f)
                throw new InvalidOperationException("Particle death event lifetime must be non-negative.");

            Events.Send(new ParticleDeathEvent3D(
                ParticleEventDispatcher.NodeOf(native.Emitter), position, velocity, native.Lifetime));
        }
    }

    internal static void DispatchNativeCollisions(ReadOnlySpan<FfiParticleCollisionEvent> events)
    {
        foreach (var native in events)
        {
            ParticleEventDispatcher.RequireDimension(native.Dimension, ParticleSystemNative.Dimension3D);
            Vector3 position = ParticleEventDispatcher.ToVector3(native.Position);
            Vector3 normal = ParticleEventDispatcher.ToVector3(native.Normal);
            RuntimeReferenceGuards.RequireFinite(position, nameof(ParticleCollisionEvent3D.Position));
            RuntimeReferenceGuards.RequireFinite(normal, nameof(ParticleCollisionEvent3D.Normal));

            Events.Send(new ParticleCollisionEvent3D(
                ParticleEventDispatcher.NodeOf(native.Emitter),
                position,
                normal,
                ParticleEventDispatcher.NodeOf(native.CollidedEntity)));
        }
    }

    internal static void DispatchNativeFinished(ReadOnlySpan<FfiParticleSystemFinishedEvent> events)
    {
        foreach (var native in events)
        {
            ParticleEventDispatcher.RequireDimension(native.Dimension, ParticleSystemNative.Dimension3D);
            Events.Send(new ParticleSystemFinishedEvent3D(ParticleEventDispatcher.NodeOf(native.Emitter)));
        }
    }
}
