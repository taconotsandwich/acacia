using System.Numerics;
using Acacia.Engine.Input;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenMaterialTargetTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    [Fact]
    public void VectorColorTargetsExposeHdrWithoutChangingBoundedColor()
    {
        WithMaterials(
            (builtin, _) =>
            {
                Assert.Equal(
                    TweenError.TypeMismatch,
                    Assert
                        .Throws<TweenException>(() => TweenTargets.MaterialColor<float>(builtin, "emissive_color"))
                        .Error
                );
                TweenClip
                    .To(
                        TweenTargets.MaterialColor<Vector4>(builtin, "emissive_color"),
                        new Vector4(4, 6, 8, 1),
                        1,
                        Manual
                    )
                    .Play();
                TweenPlugin.Advance(1);
                Assert.Equal(new Vector3(4, 6, 8), builtin.EmissiveColor);
                Assert.Throws<TweenException>(() =>
                    TweenClip.To(TweenTargets.MaterialColor(builtin, "emissive_color"), Color.White, 1, Manual).Play()
                );
            }
        );
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public void SequencesCaptureAtActivationAndUseActualMaterialValues(bool authored, bool small)
    {
        WithMaterials(
            (builtin, project) =>
            {
                var target = authored
                    ? TweenTargets.MaterialFloat(project, "roughness")
                    : TweenTargets.MaterialFloat(builtin, "roughness");
                float start = authored ? project.Roughness : builtin.Roughness;
                var sequence = TweenClip.To(target, 1f, 1).Append(TweenClip.To(target, 0f, 1)).With(Manual);
                int calls = 0;
                var handle = sequence.Play().OnComplete(() => calls++);
                Assert.Equal(start, authored ? project.Roughness : builtin.Roughness);
                if (authored)
                    Assert.Equal((byte)0, OverridePresent());
                if (small)
                    for (int i = 0; i < 6; i++)
                        TweenPlugin.Advance(0.25);
                else
                    TweenPlugin.Advance(1.5);
                Assert.Equal(0.5f, authored ? project.Roughness : builtin.Roughness);
                TweenPlugin.Advance(0.5);
                Assert.False(handle.IsActive);
                Assert.Equal(0f, authored ? project.Roughness : builtin.Roughness);
                Assert.Equal(1, calls);
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            }
        );
    }

    [Fact]
    public void ColorTargetsPreserveAlphaAndRejectIncompatibleTypes()
    {
        WithMaterials(
            (builtin, project) =>
            {
                Assert.Equal(
                    TweenError.TypeMismatch,
                    Assert
                        .Throws<TweenException>(() =>
                            TweenClip.To(TweenTargets.MaterialFloat(builtin, "base_color"), 1f, 1, Manual).Play()
                        )
                        .Error
                );
                Assert.Equal(
                    TweenError.TypeMismatch,
                    Assert
                        .Throws<TweenException>(() =>
                            TweenClip
                                .To(TweenTargets.MaterialColor(project, "roughness"), new Color(1, 1, 1, 1), 1, Manual)
                                .Play()
                        )
                        .Error
                );
                Assert.Equal(
                    TweenError.InvalidValue,
                    Assert
                        .Throws<TweenException>(() =>
                            TweenClip
                                .To(
                                    TweenTargets.MaterialColor(builtin, "emissive_color"),
                                    new Color(0, 0, 0, 0),
                                    1,
                                    Manual
                                )
                                .Play()
                        )
                        .Error
                );
                TweenClip
                    .To(TweenTargets.MaterialColor(builtin, "base_color"), new Color(0, 0, 0, 0), 1)
                    .Join(TweenClip.To(TweenTargets.MaterialColor(project, "tint"), new Color(0, 0, 0, 0), 1))
                    .Join(TweenClip.To(TweenTargets.MaterialColor(builtin, "emissive_color"), new Color(1, 1, 1, 1), 1))
                    .With(Manual)
                    .Play();
                TweenPlugin.Advance(0.5);
                Assert.Equal(0.735357f, builtin.BaseColor.R, 5);
                Assert.Equal(0.735357f, builtin.BaseColor.G, 5);
                Assert.Equal(0.735357f, builtin.BaseColor.B, 5);
                Assert.Equal(0.5f, builtin.BaseColor.A);
                Assert.Equal(builtin.BaseColor, project.Tint);
                Assert.Equal(0.735357f, builtin.EmissiveColor.X, 5);
                Assert.Equal(0.735357f, builtin.EmissiveColor.Y, 5);
                Assert.Equal(0.735357f, builtin.EmissiveColor.Z, 5);
            }
        );
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public void PreviewRestoresExistingAndAbsentAuthoredOverrides(bool overridden, bool seekBack)
    {
        WithMaterials(
            (_, project) =>
            {
                project.Other = 0.125f;
                if (overridden)
                    project.Roughness = 0.5f;
                var clip = TweenClip.To(TweenTargets.MaterialFloat(project, "roughness"), 1f, 1, Manual);
                using (var preview = TweenPreview.Begin(clip))
                {
                    preview.Seek(0.5);
                    Assert.Equal(overridden ? 0.75f : 0.625f, project.Roughness);
                    if (seekBack)
                        preview.Seek(0.25);
                }
                Assert.Equal(overridden ? 0.5f : 0.25f, project.Roughness);
                Assert.Equal(overridden ? (byte)1 : (byte)0, OverridePresent());
                Assert.Equal(0.125f, project.Other);
            }
        );
    }

    [Theory]
    [InlineData(false, false, false)]
    [InlineData(false, true, true)]
    [InlineData(true, false, true)]
    [InlineData(true, true, false)]
    public void ReplacementAndRemovalReapPausedAndDelayedTargets(bool authored, bool replace, bool complete)
    {
        WithMaterials(
            (builtin, project) =>
            {
                var target = authored
                    ? TweenTargets.MaterialFloat(project, "roughness")
                    : TweenTargets.MaterialFloat(builtin, "roughness");
                var handle = TweenClip.To(target, 1f, 1, Manual with { Delay = complete ? 0 : 100 }).Play();
                if (complete)
                    handle.Pause();
                var expected = authored && replace ? TweenOutcome.BindingInvalidated : TweenOutcome.TargetDestroyed;
                int calls = 0;
                handle.OnTerminated(result =>
                {
                    Assert.Equal(expected, result.Outcome);
                    calls++;
                });
                var (lo, hi) = authored ? Material.GuidToLoHi(project.Asset.Id.Value) : (builtin.IdLo, builtin.IdHi);
                Assert.Equal(
                    (byte)1,
                    NativeTestFixtures.acacia_test_tween_material_change(lo, hi, replace ? (byte)1 : (byte)0)
                );
                if (complete)
                {
                    handle.Complete();
                    TweenPlugin.DrainCallbacks();
                }
                else
                    TweenPlugin.Advance(0.1);
                Assert.False(handle.IsActive);
                Assert.Equal(1, calls);
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            }
        );
    }

    [Fact]
    public void NamedSerializedTargetsRetainSharedReplacementSemantics()
    {
        WithMaterials(
            (builtin, _) =>
            {
                var target = TweenTargets.MaterialFloat(builtin, "roughness");
                var first = TweenClip.To(target, 1f, 1, Manual).Play();
                var firstWait = first.WaitAsync(TestContext.Current.CancellationToken);
                TweenPlugin.Advance(0.25);
                var clip = TweenClip.To(TweenTarget<float>.Named("surface"), 0f, 1, Manual);
                clip = TweenClip.Deserialize(clip.Serialize());
                var bindings = new TweenBindings().BindTarget("surface", target);
                var second = clip.Play(bindings);
                TweenPlugin.Advance(0.25);
                Assert.Equal(TweenOutcome.Replaced, firstWait.Outcome());
                Assert.True(second.IsActive);
            }
        );
    }

    private sealed class AuthoredMaterial : ProjectMaterial
    {
        private readonly ulong _roughness = Key(0),
            _other = Key(1),
            _tint = Key(2);

        internal AuthoredMaterial(ulong signature)
            : base(AssetRef<MaterialAsset>.From(AssetId.FromStableName("test://tween-material")), signature) { }

        internal float Roughness
        {
            get => GetFloat(_roughness);
            set => SetFloat(_roughness, value);
        }
        internal float Other
        {
            get => GetFloat(_other);
            set => SetFloat(_other, value);
        }
        internal Color Tint => GetColor(_tint);
    }

    private static ulong Key(byte kind) => NativeTestFixtures.acacia_test_tween_material_property_key(kind);

    private static byte OverridePresent() => NativeTestFixtures.acacia_test_tween_material_override_present();

    private static void WithMaterials(Action<PbrMaterial, AuthoredMaterial> action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween material adapters",
                "acacia_test_tween_material_install",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            ulong signature = NativeTestFixtures.acacia_test_tween_material_install();
            Assert.NotEqual(0ul, signature);
            action(new PbrMaterial(), new AuthoredMaterial(signature));
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
