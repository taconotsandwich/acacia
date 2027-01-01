using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles2D;

/// <summary>
/// The native calls of the 2D particle systems
/// (<c>acacia_particle_system2d_*</c>).
/// </summary>
internal sealed class ParticleSystemNative2D : ParticleSystemNative
{
    internal ParticleSystemNative2D(Entity entity, byte backend, string typeName)
        : base(entity, backend, typeName) { }

    internal override StatusCode NativeGet(nint data) =>
        NativeMethods.acacia_particle_system2d_get(Entity, Backend, data);

    internal override StatusCode NativeSet(nint data) =>
        NativeMethods.acacia_particle_system2d_set(Entity, Backend, data);

    internal override StatusCode NativeGetStatus(nint status) =>
        NativeMethods.acacia_particle_system2d_get_status(Entity, Backend, status);

    internal override StatusCode NativePlay() => NativeMethods.acacia_particle_system2d_play(Entity, Backend);

    internal override StatusCode NativePause() => NativeMethods.acacia_particle_system2d_pause(Entity, Backend);

    internal override StatusCode NativeStop(byte behavior) =>
        NativeMethods.acacia_particle_system2d_stop(Entity, Backend, behavior);

    internal override StatusCode NativeRestart(byte keepSeed) =>
        NativeMethods.acacia_particle_system2d_restart(Entity, Backend, keepSeed);

    internal override StatusCode NativeClear() => NativeMethods.acacia_particle_system2d_clear(Entity, Backend);

    internal override StatusCode NativeSimulate(float seconds, byte restart) =>
        NativeMethods.acacia_particle_system2d_simulate(Entity, Backend, seconds, restart);

    internal override StatusCode NativeEmit(uint count) =>
        NativeMethods.acacia_particle_system2d_emit(Entity, Backend, count);

    internal override StatusCode NativeEmitWith(uint count, nint overrides) =>
        NativeMethods.acacia_particle_system2d_emit_with(Entity, Backend, count, overrides);

    internal override StatusCode NativeSetParameter(nint name, int length, nint value) =>
        NativeMethods.acacia_particle_system2d_set_parameter(Entity, Backend, name, length, value);

    internal override StatusCode NativeGetParameter(nint name, int length, nint value) =>
        NativeMethods.acacia_particle_system2d_get_parameter(Entity, Backend, name, length, value);

    internal override StatusCode NativeHasParameter(nint name, int length, nint has) =>
        NativeMethods.acacia_particle_system2d_has_parameter(Entity, Backend, name, length, has);

    internal override StatusCode NativeResetParameter(nint name, int length, nint removed) =>
        NativeMethods.acacia_particle_system2d_reset_parameter(Entity, Backend, name, length, removed);

    internal override StatusCode NativeClearParameters() =>
        NativeMethods.acacia_particle_system2d_clear_parameters(Entity, Backend);

    internal unsafe void SimulateStep(
        AssetRef<ParticleEffectAsset> effect,
        float deltaTime,
        Vector2 position,
        float rotation
    )
    {
        byte* idBytes = stackalloc byte[16];
        PrepareStep(effect, deltaTime, new Span<byte>(idBytes, 16));
        ParticleSystemException.RequireFinite(
            new Vector3(position.X, position.Y, 0f),
            ParticleSystemError.PoseOutOfRange,
            nameof(position)
        );
        ParticleSystemException.RequireFinite([rotation], ParticleSystemError.PoseOutOfRange, nameof(rotation));
        Check(
            NativeMethods.acacia_particle_system2d_simulate_step(
                Entity,
                Backend,
                (IntPtr)idBytes,
                deltaTime,
                new Vec3
                {
                    X = position.X,
                    Y = position.Y,
                    Z = 0f,
                },
                rotation
            )
        );
    }

    internal override StatusCode NativeGetClock(nint buffer, int capacity, nint length) =>
        NativeMethods.acacia_particle_system2d_get_clock(Entity, Backend, buffer, capacity, length);

    internal override StatusCode NativeSetClock(nint name, int length) =>
        NativeMethods.acacia_particle_system2d_set_clock(Entity, Backend, name, length);

    internal override StatusCode NativeGetParticles(nint destination, int capacity, nint live) =>
        NativeMethods.acacia_particle_system2d_get_particles(Entity, Backend, destination, capacity, live);

    internal override StatusCode NativeSetParticles(nint particles, int count, nint written) =>
        NativeMethods.acacia_particle_system2d_set_particles(Entity, Backend, particles, count, written);
}
