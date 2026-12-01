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

    internal static void DispatchNativeDeaths(ReadOnlySpan<FfiParticleDeathEvent> events) =>
        ParticleEventDispatcher.DispatchDeaths(
            events,
            ParticleSystemNative.Dimension2D,
            static (emitter, position, velocity, lifetime) => new ParticleDeathEvent2D(
                emitter,
                ParticleEventDispatcher.ToVector2(position),
                ParticleEventDispatcher.ToVector2(velocity),
                lifetime));

    internal static void DispatchNativeCollisions(ReadOnlySpan<FfiParticleCollisionEvent> events) =>
        ParticleEventDispatcher.DispatchCollisions(
            events,
            ParticleSystemNative.Dimension2D,
            static (emitter, position, normal, collidedNode) => new ParticleCollisionEvent2D(
                emitter,
                ParticleEventDispatcher.ToVector2(position),
                ParticleEventDispatcher.ToVector2(normal),
                collidedNode));

    internal static void DispatchNativeFinished(ReadOnlySpan<FfiParticleSystemFinishedEvent> events) =>
        ParticleEventDispatcher.DispatchFinished(
            events,
            ParticleSystemNative.Dimension2D,
            static emitter => new ParticleSystemFinishedEvent2D(emitter));
}
