using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenMaterialTargetTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    // The project material rows, as the fixture scene names them by index.
    private const byte RoughnessRow = 0;
    private const byte OtherRow = 2;

    private static readonly MaterialPropertyKey Roughness = new("roughness");
    private static readonly MaterialPropertyKey Tint = new("tint");
    private static readonly MaterialPropertyKey Other = new("other");

    [Fact]
    public void KeysHashAsTheEngineHashesPropertyNames()
    {
        WithRenderers(
            (_, _) =>
            {
                string[] names = { "roughness", "tint", "other", "glow" };
                for (byte index = 0; index < names.Length; index++)
                    Assert.Equal(
                        NativeTestFixtures.acacia_test_tween_material_property_key(index),
                        new MaterialPropertyKey(names[index]).Bits
                    );
                Assert.Equal(Roughness, PbrMaterialKeys.Roughness);
            }
        );
    }

    [Fact]
    public void VectorColorTargetsExposeHdrWithoutChangingBoundedColor()
    {
        WithRenderers(
            (builtin, _) =>
            {
                Assert.Equal(
                    TweenError.TypeMismatch,
                    Assert
                        .Throws<TweenException>(() =>
                            TweenTarget.MaterialColor<float>(builtin.Entity, PbrMaterialKeys.EmissiveColor)
                        )
                        .Error
                );
                TweenClip
                    .To(
                        TweenTarget.MaterialColor<Vector4>(builtin.Entity, PbrMaterialKeys.EmissiveColor),
                        new Vector4(4, 6, 8, 1),
                        1,
                        Manual
                    )
                    .Play();
                TweenPlugin.Advance(1);
                Assert.True(builtin.TryGetVector3(PbrMaterialKeys.EmissiveColor, out Vector3 emissive));
                Assert.Equal(new Vector3(4, 6, 8), emissive);
                Assert.Throws<TweenException>(() =>
                    TweenClip
                        .To(
                            TweenTarget.MaterialColor(builtin.Entity, PbrMaterialKeys.EmissiveColor),
                            Color.White,
                            1,
                            Manual
                        )
                        .Play()
                );
            }
        );
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public void SequencesCaptureAtActivationAndWriteTheRendererOverride(bool authored, bool small)
    {
        WithRenderers(
            (builtin, project) =>
            {
                MaterialOverrides overrides = authored ? project : builtin;
                var target = TweenTarget.MaterialFloat(overrides.Entity, Roughness);
                var sequence = TweenClip.To(target, 1f, 1).Append(TweenClip.To(target, 0f, 1)).With(Manual);
                int calls = 0;
                var handle = sequence.Play().OnComplete(() => calls++);
                Assert.False(overrides.TryGetFloat(Roughness, out _));
                Assert.Equal((byte)0, OverridePresent(overrides, RoughnessRow));
                if (small)
                    for (int i = 0; i < 6; i++)
                        TweenPlugin.Advance(0.25);
                else
                    TweenPlugin.Advance(1.5);
                Assert.Equal(0.5f, Float(overrides, Roughness));
                TweenPlugin.Advance(0.5);
                Assert.False(handle.IsActive);
                Assert.Equal(0f, Float(overrides, Roughness));
                Assert.Equal(1, calls);
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
            }
        );
    }

    [Fact]
    public void ColorTargetsPreserveAlphaAndRejectIncompatibleTypes()
    {
        WithRenderers(
            (builtin, project) =>
            {
                Assert.Equal(
                    TweenError.TypeMismatch,
                    Assert
                        .Throws<TweenException>(() =>
                            TweenClip
                                .To(TweenTarget.MaterialFloat(builtin.Entity, PbrMaterialKeys.BaseColor), 1f, 1, Manual)
                                .Play()
                        )
                        .Error
                );
                Assert.Equal(
                    TweenError.TypeMismatch,
                    Assert
                        .Throws<TweenException>(() =>
                            TweenClip
                                .To(
                                    TweenTarget.MaterialColor(project.Entity, Roughness),
                                    new Color(1, 1, 1, 1),
                                    1,
                                    Manual
                                )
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
                                    TweenTarget.MaterialColor(builtin.Entity, PbrMaterialKeys.EmissiveColor),
                                    new Color(0, 0, 0, 0),
                                    1,
                                    Manual
                                )
                                .Play()
                        )
                        .Error
                );
                TweenClip
                    .To(TweenTarget.MaterialColor(builtin.Entity, PbrMaterialKeys.BaseColor), new Color(0, 0, 0, 0), 1)
                    .Join(TweenClip.To(TweenTarget.MaterialColor(project.Entity, Tint), new Color(0, 0, 0, 0), 1))
                    .Join(
                        TweenClip.To(
                            TweenTarget.MaterialColor(builtin.Entity, PbrMaterialKeys.EmissiveColor),
                            new Color(1, 1, 1, 1),
                            1
                        )
                    )
                    .With(Manual)
                    .Play();
                TweenPlugin.Advance(0.5);
                Assert.True(builtin.TryGetColor(PbrMaterialKeys.BaseColor, out Color baseColor));
                Assert.Equal(0.735357f, baseColor.R, 5);
                Assert.Equal(0.735357f, baseColor.G, 5);
                Assert.Equal(0.735357f, baseColor.B, 5);
                Assert.Equal(0.5f, baseColor.A);
                Assert.True(project.TryGetColor(Tint, out Color tint));
                Assert.Equal(baseColor, tint);
                Assert.True(builtin.TryGetVector3(PbrMaterialKeys.EmissiveColor, out Vector3 emissive));
                Assert.Equal(0.735357f, emissive.X, 5);
                Assert.Equal(0.735357f, emissive.Y, 5);
                Assert.Equal(0.735357f, emissive.Z, 5);
            }
        );
    }

    [Fact]
    public void AScriptAndATweenStoreAColorAsItIs()
    {
        WithRenderers(
            (builtin, project) =>
            {
                var color = new Color(0.9f, 0.5f, 0.25f, 0.75f);
                foreach (var (overrides, key) in new[] { (builtin, PbrMaterialKeys.BaseColor), (project, Tint) })
                {
                    overrides.SetColor(key, color);
                    Assert.True(overrides.TryGetColor(key, out Color set));
                    Assert.Equal(color, set);
                    overrides.Clear(key);
                    TweenClip.To(TweenTarget.MaterialColor(overrides.Entity, key), color, 1, Manual).Play();
                    TweenPlugin.Advance(1);
                    Assert.True(overrides.TryGetColor(key, out Color tweened));
                    Assert.Equal(color, tweened);
                }
            }
        );
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(false, true)]
    [InlineData(true, false)]
    [InlineData(true, true)]
    public void PreviewRestoresExistingAndAbsentOverrides(bool overridden, bool seekBack)
    {
        WithRenderers(
            (_, project) =>
            {
                project.SetFloat(Other, 0.125f);
                if (overridden)
                    project.SetFloat(Roughness, 0.5f);
                var clip = TweenClip.To(TweenTarget.MaterialFloat(project.Entity, Roughness), 1f, 1, Manual);
                using (var preview = TweenPreview.Begin(clip))
                {
                    preview.Seek(0.5);
                    Assert.Equal(overridden ? 0.75f : 0.625f, Float(project, Roughness));
                    if (seekBack)
                        preview.Seek(0.25);
                }
                Assert.Equal(overridden, project.TryGetFloat(Roughness, out float roughness));
                if (overridden)
                    Assert.Equal(0.5f, roughness);
                Assert.Equal(overridden ? (byte)1 : (byte)0, OverridePresent(project, RoughnessRow));
                Assert.Equal(0.125f, Float(project, Other));
                Assert.Equal((byte)1, OverridePresent(project, OtherRow));
            }
        );
    }

    [Fact]
    public void RenderersSharingAMaterialTweenIndependently()
    {
        WithRenderers(
            (_, first) =>
            {
                MaterialOverrides second = Overrides(1);
                var up = TweenClip.To(TweenTarget.MaterialFloat(first.Entity, Roughness), 1f, 1, Manual).Play();
                var down = TweenClip.To(TweenTarget.MaterialFloat(second.Entity, Roughness), 0f, 1, Manual).Play();
                TweenPlugin.Advance(0.5);
                Assert.True(up.IsActive);
                Assert.True(down.IsActive);
                Assert.Equal(0.625f, Float(first, Roughness));
                Assert.Equal(0.125f, Float(second, Roughness));
            }
        );
    }

    // change: 0 removes the mesh renderer, 1 points it at the other material,
    // 2 drops its material's layout, 3 despawns the entity.
    [Theory]
    [InlineData(false, (byte)0, false)]
    [InlineData(false, (byte)1, true)]
    [InlineData(true, (byte)2, true)]
    [InlineData(true, (byte)3, false)]
    public void RendererAndMaterialChangesReapPausedAndDelayedTargets(bool authored, byte change, bool complete)
    {
        WithRenderers(
            (builtin, project) =>
            {
                MaterialOverrides overrides = authored ? project : builtin;
                var target = TweenTarget.MaterialFloat(overrides.Entity, Roughness);
                var handle = TweenClip.To(target, 1f, 1, Manual with { Delay = complete ? 0 : 100 }).Play();
                if (complete)
                    handle.Pause();
                var expected = change is 0 or 3 ? TweenOutcome.TargetDestroyed : TweenOutcome.BindingInvalidated;
                int calls = 0;
                handle.OnTerminated(result =>
                {
                    Assert.Equal(expected, result.Outcome);
                    calls++;
                });
                Assert.Equal(
                    (byte)1,
                    NativeTestFixtures.acacia_test_tween_material_change(overrides.Entity.Bits, change)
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
        WithRenderers(
            (builtin, _) =>
            {
                var target = TweenTarget.MaterialFloat(builtin.Entity, Roughness);
                var first = TweenClip.To(target, 1f, 1, Manual).Play();
                var firstWait = first.WaitAsync(TestContext.Current.CancellationToken);
                TweenPlugin.Advance(0.25);
                var clip = TweenClip.To(TweenTarget.Named<float>("surface"), 0f, 1, Manual);
                clip = TweenClip.Deserialize(clip.Serialize());
                var bindings = new TweenBindings().BindTarget("surface", target);
                var second = clip.Play(bindings);
                TweenPlugin.Advance(0.25);
                Assert.Equal(TweenOutcome.Replaced, firstWait.Outcome());
                Assert.True(second.IsActive);
            }
        );
    }

    [Fact]
    public void AnEntityNobodyMadeIsRejected()
    {
        Assert.Throws<TweenException>(() => TweenTarget.MaterialFloat(default, Roughness));
        Assert.Throws<TweenException>(() => TweenTarget.MaterialColor(default, Tint));
        Assert.Throws<TweenException>(() => TweenTarget.MaterialColor<Vector4>(default, Tint));
    }

    private static float Float(MaterialOverrides overrides, MaterialPropertyKey key)
    {
        Assert.True(overrides.TryGetFloat(key, out float value));
        return value;
    }

    private static byte OverridePresent(MaterialOverrides overrides, byte row) =>
        NativeTestFixtures.acacia_test_tween_material_override_present(overrides.Entity.Bits, row);

    /// <summary>The overrides of a new mesh renderer drawing the built-in (0) or project (1) material.</summary>
    private static MaterialOverrides Overrides(byte material)
    {
        ulong entity = NativeTestFixtures.acacia_test_tween_material_install(material);
        Assert.NotEqual(0ul, entity);
        return new MeshRenderer(new Entity(entity)).MaterialOverrides;
    }

    private static void WithRenderers(Action<MaterialOverrides, MaterialOverrides> action)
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
            action(Overrides(0), Overrides(1));
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
