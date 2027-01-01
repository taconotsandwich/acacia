using System.Numerics;
using Acacia.Engine.Particles;

namespace Acacia.Engine.Particles3D;

/// <summary>
/// The native calls of the 3D particle systems
/// (<c>acacia_particle_system3d_*</c>).
/// </summary>
internal sealed class ParticleSystemNative3D : ParticleSystemNative
{
    internal ParticleSystemNative3D(Entity entity, byte backend, string typeName)
        : base(entity, backend, typeName) { }

    internal override StatusCode NativeGet(nint data) =>
        NativeMethods.acacia_particle_system3d_get(Entity, Backend, data);

    internal override StatusCode NativeSet(nint data) =>
        NativeMethods.acacia_particle_system3d_set(Entity, Backend, data);

    internal override StatusCode NativeGetStatus(nint status) =>
        NativeMethods.acacia_particle_system3d_get_status(Entity, Backend, status);

    internal override StatusCode NativePlay() => NativeMethods.acacia_particle_system3d_play(Entity, Backend);

    internal override StatusCode NativePause() => NativeMethods.acacia_particle_system3d_pause(Entity, Backend);

    internal override StatusCode NativeStop(byte behavior) =>
        NativeMethods.acacia_particle_system3d_stop(Entity, Backend, behavior);

    internal override StatusCode NativeRestart(byte keepSeed) =>
        NativeMethods.acacia_particle_system3d_restart(Entity, Backend, keepSeed);

    internal override StatusCode NativeClear() => NativeMethods.acacia_particle_system3d_clear(Entity, Backend);

    internal override StatusCode NativeSimulate(float seconds, byte restart) =>
        NativeMethods.acacia_particle_system3d_simulate(Entity, Backend, seconds, restart);

    internal override StatusCode NativeEmit(uint count) =>
        NativeMethods.acacia_particle_system3d_emit(Entity, Backend, count);

    internal override StatusCode NativeEmitWith(uint count, nint overrides) =>
        NativeMethods.acacia_particle_system3d_emit_with(Entity, Backend, count, overrides);

    internal override StatusCode NativeSetParameter(nint name, int length, nint value) =>
        NativeMethods.acacia_particle_system3d_set_parameter(Entity, Backend, name, length, value);

    internal override StatusCode NativeGetParameter(nint name, int length, nint value) =>
        NativeMethods.acacia_particle_system3d_get_parameter(Entity, Backend, name, length, value);

    internal override StatusCode NativeHasParameter(nint name, int length, nint has) =>
        NativeMethods.acacia_particle_system3d_has_parameter(Entity, Backend, name, length, has);

    internal override StatusCode NativeResetParameter(nint name, int length, nint removed) =>
        NativeMethods.acacia_particle_system3d_reset_parameter(Entity, Backend, name, length, removed);

    internal override StatusCode NativeClearParameters() =>
        NativeMethods.acacia_particle_system3d_clear_parameters(Entity, Backend);

    internal unsafe void SimulateStep(
        AssetRef<ParticleEffectAsset> effect,
        float deltaTime,
        Vector3 position,
        Quaternion rotation
    )
    {
        byte* idBytes = stackalloc byte[16];
        PrepareStep(effect, deltaTime, new Span<byte>(idBytes, 16));
        ParticleSystemException.RequireFinite(position, ParticleSystemError.PoseOutOfRange, nameof(position));
        float length = rotation.LengthSquared();
        if (!float.IsFinite(length) || length <= 0f)
            throw new ParticleSystemException(
                ParticleSystemError.PoseOutOfRange,
                $"{nameof(rotation)} must be finite and not zero."
            );
        Check(
            NativeMethods.acacia_particle_system3d_simulate_step(
                Entity,
                Backend,
                (IntPtr)idBytes,
                deltaTime,
                new Vec3
                {
                    X = position.X,
                    Y = position.Y,
                    Z = position.Z,
                },
                new Quat
                {
                    X = rotation.X,
                    Y = rotation.Y,
                    Z = rotation.Z,
                    W = rotation.W,
                }
            )
        );
    }

    internal override StatusCode NativeGetClock(nint buffer, int capacity, nint length) =>
        NativeMethods.acacia_particle_system3d_get_clock(Entity, Backend, buffer, capacity, length);

    internal override StatusCode NativeSetClock(nint name, int length) =>
        NativeMethods.acacia_particle_system3d_set_clock(Entity, Backend, name, length);

    internal override StatusCode NativeGetParticles(nint destination, int capacity, nint live) =>
        NativeMethods.acacia_particle_system3d_get_particles(Entity, Backend, destination, capacity, live);

    internal override StatusCode NativeSetParticles(nint particles, int count, nint written) =>
        NativeMethods.acacia_particle_system3d_set_particles(Entity, Backend, particles, count, written);
}
