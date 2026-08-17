using System.Numerics;

namespace Acacia.Engine.Particles;

internal static class ParticleEventDispatcher
{
    private static bool s_nativeEventsAvailable = true;

    internal static void DrainAndDispatch()
    {
        if (!s_nativeEventsAvailable)
            return;

        try
        {
            DrainAndDispatchNative();
        }
        catch (EntryPointNotFoundException)
        {
            s_nativeEventsAvailable = false;
        }
        catch (DllNotFoundException)
        {
            s_nativeEventsAvailable = false;
        }
    }

    private static void DrainAndDispatchNative()
    {
        const int ChunkSize = 64;
        Span<FfiParticleDeathEvent> deathBuffer = stackalloc FfiParticleDeathEvent[ChunkSize];

        while (true)
        {
            int count;
            unsafe
            {
                fixed (FfiParticleDeathEvent* ptr = deathBuffer)
                    count = NativeMethods.acacia_particle_death_events_read((IntPtr)ptr, deathBuffer.Length);
            }

            if (count < 0)
                throw new InvalidOperationException("Native particle death event drain failed.");

            DispatchNativeDeaths(deathBuffer[..count]);

            if (count < ChunkSize)
                break;
        }

        Span<FfiParticleCollisionEvent> collisionBuffer = stackalloc FfiParticleCollisionEvent[ChunkSize];

        while (true)
        {
            int count;
            unsafe
            {
                fixed (FfiParticleCollisionEvent* ptr = collisionBuffer)
                    count = NativeMethods.acacia_particle_collision_events_read((IntPtr)ptr, collisionBuffer.Length);
            }

            if (count < 0)
                throw new InvalidOperationException("Native particle collision event drain failed.");

            DispatchNativeCollisions(collisionBuffer[..count]);

            if (count < ChunkSize)
                return;
        }
    }

    internal static void DispatchNativeDeaths(ReadOnlySpan<FfiParticleDeathEvent> events)
    {
        foreach (var native in events)
        {
            RuntimeReferenceGuards.RequireFinite(ToVector3(native.Position), nameof(ParticleDeathEvent.Position));
            RuntimeReferenceGuards.RequireFinite(ToVector3(native.Velocity), nameof(ParticleDeathEvent.Velocity));
            RuntimeReferenceGuards.RequireFinite(native.Lifetime, nameof(ParticleDeathEvent.Lifetime));
            if (native.Lifetime < 0f)
                throw new InvalidOperationException("Particle death event lifetime must be non-negative.");

            Events.Send(new ParticleDeathEvent(
                ToVector3(native.Position),
                ToVector3(native.Velocity),
                native.Lifetime));
        }
    }

    internal static void DispatchNativeCollisions(ReadOnlySpan<FfiParticleCollisionEvent> events)
    {
        foreach (var native in events)
        {
            RuntimeReferenceGuards.RequireFinite(ToVector3(native.Position), nameof(ParticleCollisionEvent.Position));
            RuntimeReferenceGuards.RequireFinite(ToVector3(native.Normal), nameof(ParticleCollisionEvent.Normal));

            Node? collidedNode = native.CollidedEntity.Bits == 0
                ? null
                : Node.TryFromEntity(native.CollidedEntity);

            Events.Send(new ParticleCollisionEvent(
                ToVector3(native.Position),
                ToVector3(native.Normal),
                collidedNode));
        }
    }

    private static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);
}
