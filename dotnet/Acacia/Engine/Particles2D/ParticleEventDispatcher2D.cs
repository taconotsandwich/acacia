using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles2D;

/// <summary>
/// Drains the native 2D particle event readers
/// (<c>acacia_particle_*2d_events_read</c>) and sends each event to scripts as
/// its 2D managed type.
/// </summary>
internal static class ParticleEventDispatcher2D
{
    internal static void Drain()
    {
        ParticleEventDispatcher.Drain<FfiParticleDeathEvent>(
            NativeMethods.acacia_particle_death2d_events_read, DispatchNativeDeaths, "2D death");
        ParticleEventDispatcher.Drain<FfiParticleCollisionEvent>(
            NativeMethods.acacia_particle_collision2d_events_read, DispatchNativeCollisions, "2D collision");
        ParticleEventDispatcher.Drain<FfiParticleSystemFinishedEvent>(
            NativeMethods.acacia_particle_finished2d_events_read, DispatchNativeFinished, "2D finished");
    }

    internal static void DispatchNativeDeaths(ReadOnlySpan<FfiParticleDeathEvent> events)
    {
        foreach (var native in events)
        {
            ParticleEventDispatcher.RequireDimension(native.Dimension, ParticleSystemNative.Dimension2D);
            Vector3 position = ParticleEventDispatcher.ToVector3(native.Position);
            Vector3 velocity = ParticleEventDispatcher.ToVector3(native.Velocity);
            RuntimeReferenceGuards.RequireFinite(position, nameof(ParticleDeathEvent2D.Position));
            RuntimeReferenceGuards.RequireFinite(velocity, nameof(ParticleDeathEvent2D.Velocity));
            RuntimeReferenceGuards.RequireFinite(native.Lifetime, nameof(ParticleDeathEvent2D.Lifetime));
            if (native.Lifetime < 0f)
                throw new InvalidOperationException("Particle death event lifetime must be non-negative.");

            Events.Send(new ParticleDeathEvent2D(
                ParticleEventDispatcher.NodeOf(native.Emitter),
                ToVector2(position),
                ToVector2(velocity),
                native.Lifetime));
        }
    }

    internal static void DispatchNativeCollisions(ReadOnlySpan<FfiParticleCollisionEvent> events)
    {
        foreach (var native in events)
        {
            ParticleEventDispatcher.RequireDimension(native.Dimension, ParticleSystemNative.Dimension2D);
            Vector3 position = ParticleEventDispatcher.ToVector3(native.Position);
            Vector3 normal = ParticleEventDispatcher.ToVector3(native.Normal);
            RuntimeReferenceGuards.RequireFinite(position, nameof(ParticleCollisionEvent2D.Position));
            RuntimeReferenceGuards.RequireFinite(normal, nameof(ParticleCollisionEvent2D.Normal));

            Events.Send(new ParticleCollisionEvent2D(
                ParticleEventDispatcher.NodeOf(native.Emitter),
                ToVector2(position),
                ToVector2(normal),
                ParticleEventDispatcher.NodeOf(native.CollidedEntity)));
        }
    }

    internal static void DispatchNativeFinished(ReadOnlySpan<FfiParticleSystemFinishedEvent> events)
    {
        foreach (var native in events)
        {
            ParticleEventDispatcher.RequireDimension(native.Dimension, ParticleSystemNative.Dimension2D);
            Events.Send(new ParticleSystemFinishedEvent2D(ParticleEventDispatcher.NodeOf(native.Emitter)));
        }
    }

    private static Vector2 ToVector2(Vector3 value) => new(value.X, value.Y);
}
