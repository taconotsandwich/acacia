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

    internal static void DispatchNativeDeaths(ReadOnlySpan<FfiParticleDeathEvent> events) =>
        ParticleEventDispatcher.DispatchDeaths(
            events,
            ParticleSystemNative.Dimension3D,
            static (emitter, position, velocity, lifetime) => new ParticleDeathEvent3D(
                emitter,
                ParticleEventDispatcher.ToVector3(position),
                ParticleEventDispatcher.ToVector3(velocity),
                lifetime));

    internal static void DispatchNativeCollisions(ReadOnlySpan<FfiParticleCollisionEvent> events) =>
        ParticleEventDispatcher.DispatchCollisions(
            events,
            ParticleSystemNative.Dimension3D,
            static (emitter, position, normal, collidedNode) => new ParticleCollisionEvent3D(
                emitter,
                ParticleEventDispatcher.ToVector3(position),
                ParticleEventDispatcher.ToVector3(normal),
                collidedNode));

    internal static void DispatchNativeFinished(ReadOnlySpan<FfiParticleSystemFinishedEvent> events) =>
        ParticleEventDispatcher.DispatchFinished(
            events,
            ParticleSystemNative.Dimension3D,
            static emitter => new ParticleSystemFinishedEvent3D(emitter));
}
