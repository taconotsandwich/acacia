using System.Numerics;

namespace Acacia.Engine;

internal static class ParticleEventDispatcher
{
    internal static void DrainAndDispatch()
    {
        const int ChunkSize = 64;
        Span<FfiParticleDeathEvent> buffer = stackalloc FfiParticleDeathEvent[ChunkSize];

        while (true)
        {
            int count;
            unsafe
            {
                fixed (FfiParticleDeathEvent* ptr = buffer)
                    count = NativeMethods.acacia_particle_death_events_read((IntPtr)ptr, buffer.Length);
            }

            if (count < 0)
                throw new InvalidOperationException("Native particle death event drain failed.");

            DispatchNativeDeaths(buffer[..count]);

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

    private static Vector3 ToVector3(Vec3 value) => new(value.X, value.Y, value.Z);
}
