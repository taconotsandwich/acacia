using System.Numerics;
using Acacia.Engine.Particles;
using Acacia.Engine.Particles2D;
using Acacia.Engine.Particles3D;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Managed-side validation of the particle system API: every invalid value
/// throws before a native call, so these run without the particle natives.
/// </summary>
public class ParticleApiValidationTests
{
    [Fact]
    public void ParticleSystem3D_RejectsInvalidValuesBeforeNativeCall()
    {
        var particles = new CpuParticleSystem3D(TestEntity(60));

        Assert.Throws<ArgumentOutOfRangeException>(() => particles.SeedMode = (ParticleSeedMode)9);
        Assert.Throws<ArgumentOutOfRangeException>(() => particles.FinishedAction = (ParticleFinishedAction)9);
        Assert.Throws<ArgumentOutOfRangeException>(() => particles.MaxParticles = -1);
        AssertRefuses(ParticleSystemError.SimulationSpeedOutOfRange, () => particles.SimulationSpeed = -1f);
        AssertRefuses(ParticleSystemError.SimulationSpeedOutOfRange, () => particles.SimulationSpeed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => particles.Stop((ParticleStopBehavior)9));
        AssertRefuses(ParticleSystemError.SecondsOutOfRange, () => particles.Simulate(-1f));
        AssertRefuses(ParticleSystemError.SecondsOutOfRange, () => particles.Simulate(float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => particles.Emit(-1));
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(0, new ParticleEmitParams3D { Lifetime = 0f })
        );
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(0, new ParticleEmitParams3D { Position = new Vector3(float.NaN, 0f, 0f) })
        );
        AssertRefuses(ParticleSystemError.ParticleOutOfRange, () =>
            particles.SetParticles(new[] { new Particle3D { Lifetime = -1f } })
        );
        AssertRefuses(ParticleSystemError.ParticleOutOfRange, () =>
            particles.SetParticles(new[] { new Particle3D { Rotation = new Quaternion(float.NaN, 0f, 0f, 1f) } })
        );
        AssertRefuses(ParticleSystemError.ParticleOutOfRange, () =>
            particles.SetParticles(new[] { new Particle3D { AngularVelocity = new Vector3(0f, float.NaN, 0f) } })
        );
        AssertRefuses(ParticleSystemError.ParticleOutOfRange, () =>
            particles.SetParticles(new[] { new Particle3D { CustomData = new Vector4(0f, 0f, float.NaN, 0f) } })
        );
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(
                0,
                new ParticleEmitParams3D { Rotation = new Quaternion(0f, float.PositiveInfinity, 0f, 1f) }
            )
        );
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(0, new ParticleEmitParams3D { AngularVelocity = new Vector3(float.NaN, 0f, 0f) })
        );
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(0, new ParticleEmitParams3D { CustomData = new Vector4(0f, 0f, 0f, float.NaN) })
        );
        Assert.Throws<ArgumentNullException>(() => particles.Particles((List<Particle3D>)null!));
        Assert.Throws<ArgumentException>(() => particles.Parameters.SetFloat(new ParticleParameter(""), 1f));
        AssertRefuses(ParticleSystemError.ParameterNotFinite, () =>
            particles.Parameters.SetFloat(new ParticleParameter("rate"), float.NaN)
        );
        var effect = AssetRef<ParticleEffectAsset>.From(Guid.NewGuid());
        Assert.Throws<ArgumentException>(() =>
            particles.SimulateStep(AssetRef<ParticleEffectAsset>.Empty, 0.1f, Vector3.Zero, Quaternion.Identity)
        );
        AssertRefuses(ParticleSystemError.SecondsOutOfRange, () =>
            particles.SimulateStep(effect, -1f, Vector3.Zero, Quaternion.Identity)
        );
        AssertRefuses(ParticleSystemError.SecondsOutOfRange, () =>
            particles.SimulateStep(effect, float.NaN, Vector3.Zero, Quaternion.Identity)
        );
        AssertRefuses(ParticleSystemError.PoseOutOfRange, () =>
            particles.SimulateStep(effect, 0.1f, new Vector3(float.NaN, 0f, 0f), Quaternion.Identity)
        );
        AssertRefuses(ParticleSystemError.PoseOutOfRange, () =>
            particles.SimulateStep(effect, 0.1f, Vector3.Zero, default)
        );
        particles.Emit(0);
        particles.Emit(0, new ParticleEmitParams3D { Lifetime = 1f });
    }

    [Fact]
    public void ParticleSystem2D_RejectsInvalidValuesBeforeNativeCall()
    {
        var particles = new CpuParticleSystem2D(TestEntity(61));

        Assert.Throws<ArgumentOutOfRangeException>(() => particles.SeedMode = (ParticleSeedMode)9);
        Assert.Throws<ArgumentOutOfRangeException>(() => particles.FinishedAction = (ParticleFinishedAction)9);
        Assert.Throws<ArgumentOutOfRangeException>(() => particles.MaxParticles = -1);
        AssertRefuses(ParticleSystemError.SimulationSpeedOutOfRange, () => particles.SimulationSpeed = -1f);
        AssertRefuses(ParticleSystemError.SimulationSpeedOutOfRange, () => particles.SimulationSpeed = float.NaN);
        Assert.Throws<ArgumentOutOfRangeException>(() => particles.Stop((ParticleStopBehavior)9));
        AssertRefuses(ParticleSystemError.SecondsOutOfRange, () => particles.Simulate(-1f));
        AssertRefuses(ParticleSystemError.SecondsOutOfRange, () => particles.Simulate(float.PositiveInfinity));
        Assert.Throws<ArgumentOutOfRangeException>(() => particles.Emit(-1));
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(0, new ParticleEmitParams2D { Lifetime = 0f })
        );
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(0, new ParticleEmitParams2D { Position = new Vector2(float.NaN, 0f) })
        );
        AssertRefuses(ParticleSystemError.ParticleOutOfRange, () =>
            particles.SetParticles(new[] { new Particle2D { Lifetime = -1f } })
        );
        AssertRefuses(ParticleSystemError.ParticleOutOfRange, () =>
            particles.SetParticles(new[] { new Particle2D { Rotation = float.NaN } })
        );
        AssertRefuses(ParticleSystemError.ParticleOutOfRange, () =>
            particles.SetParticles(new[] { new Particle2D { AngularVelocity = float.PositiveInfinity } })
        );
        AssertRefuses(ParticleSystemError.ParticleOutOfRange, () =>
            particles.SetParticles(new[] { new Particle2D { CustomData = new Vector4(float.NaN, 0f, 0f, 0f) } })
        );
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(0, new ParticleEmitParams2D { Rotation = float.NaN })
        );
        AssertRefuses(ParticleSystemError.EmitParamsOutOfRange, () =>
            particles.Emit(0, new ParticleEmitParams2D { CustomData = new Vector4(0f, float.NaN, 0f, 0f) })
        );
        Assert.Throws<ArgumentNullException>(() => particles.Particles((List<Particle2D>)null!));
        Assert.Throws<ArgumentException>(() => particles.Parameters.SetFloat(new ParticleParameter(""), 1f));
        AssertRefuses(ParticleSystemError.ParameterNotFinite, () =>
            particles.Parameters.SetFloat(new ParticleParameter("rate"), float.NaN)
        );
        var effect = AssetRef<ParticleEffectAsset>.From(Guid.NewGuid());
        Assert.Throws<ArgumentException>(() =>
            particles.SimulateStep(AssetRef<ParticleEffectAsset>.Empty, 0.1f, Vector2.Zero, 0f)
        );
        AssertRefuses(ParticleSystemError.SecondsOutOfRange, () =>
            particles.SimulateStep(effect, -1f, Vector2.Zero, 0f)
        );
        AssertRefuses(ParticleSystemError.PoseOutOfRange, () =>
            particles.SimulateStep(effect, 0.1f, new Vector2(0f, float.PositiveInfinity), 0f)
        );
        AssertRefuses(ParticleSystemError.PoseOutOfRange, () =>
            particles.SimulateStep(effect, 0.1f, Vector2.Zero, float.NaN)
        );
        particles.Emit(0);
        particles.Emit(0, new ParticleEmitParams2D { Lifetime = 1f });
    }

    [Fact]
    public void ParticleParameters_RequireANameAndASystem()
    {
        Assert.Throws<ArgumentNullException>(() => new ParticleParameter(null!));
        Assert.Throws<ArgumentException>(() => new ParticleParameter("  "));
        var rate = new ParticleParameter("rate");
        Assert.Equal("rate", rate.Name);
        Assert.Equal(new ParticleParameter("rate"), rate);
        Assert.Throws<InvalidOperationException>(() => default(ParticleParameters).Has(new ParticleParameter("rate")));
        Assert.Throws<InvalidOperationException>(() => default(ParticleParameters).Clear());
        Assert.Throws<InvalidOperationException>(() =>
            new CpuParticleSystem3D(TestEntity(62)).Parameters.Has(default(ParticleParameter))
        );
    }

    [Fact]
    public void ParticleSystems_NameTheirBackendByType()
    {
        Assert.Equal(ParticleBackend.Cpu, new CpuParticleSystem3D(TestEntity(63)).Backend);
        Assert.Equal(ParticleBackend.Gpu, new GpuParticleSystem3D(TestEntity(64)).Backend);
        Assert.Equal(ParticleBackend.Cpu, new CpuParticleSystem2D(TestEntity(65)).Backend);
        Assert.Equal(ParticleBackend.Gpu, new GpuParticleSystem2D(TestEntity(66)).Backend);
        Assert.Null(typeof(ParticleSystem3D).GetProperty(nameof(ParticleSystem3D.Backend))!.SetMethod);
        Assert.Null(typeof(GpuParticleSystem3D).GetMethod(nameof(CpuParticleSystem3D.Particles)));
        Assert.Null(typeof(GpuParticleSystem2D).GetMethod(nameof(CpuParticleSystem2D.SetParticles)));
    }

    private static void AssertRefuses(ParticleSystemError error, Action call) =>
        Assert.Equal(error, Assert.Throws<ParticleSystemException>(call).Error);

    private static Entity TestEntity(ulong bits) => new Entity(bits);
}
