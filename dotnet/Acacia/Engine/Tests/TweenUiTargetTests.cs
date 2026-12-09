using System.Numerics;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Tweening;
using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenUiTargetTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    [Theory]
    [InlineData(false)] [InlineData(true)]
    public void SequencesScheduleUiValuesAndCaptureConsecutiveStarts(bool small)
    {
        WithCanvas((canvas, first, second) =>
        {
            var firstWidth = TweenTargets.UiFloat(canvas, first, UiPropertyId.Width);
            var secondWidth = TweenTargets.UiFloat(canvas, second, UiPropertyId.Width);
            int calls = 0;
            var handle = TweenClip.To(firstWidth, 200f, 1).Append(TweenClip.Delay(0.5))
                .Append(TweenClip.To(secondWidth, 300f, 1)).Append(TweenClip.To(secondWidth, 100f, 1))
                .With(Manual).Play().OnComplete(() => calls++);
            TweenPlugin.Advance(0.5);
            Assert.Equal(150f, Value(canvas, first, 0));
            Assert.True(float.IsNaN(Value(canvas, second, 0)), "future child must keep its authored percentage");
            TweenPlugin.Advance(0.75);
            Assert.True(float.IsNaN(Value(canvas, second, 0)));
            if (small) for (int i = 0; i < 7; i++) TweenPlugin.Advance(0.25);
            else TweenPlugin.Advance(1.75);
            Assert.Equal(200f, Value(canvas, second, 0));
            TweenPlugin.Advance(0.5);
            Assert.False(handle.IsActive); Assert.Equal(1, calls);
            Change(canvas, 4);
            Assert.Equal(100f, Value(canvas, second, 12));
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void VectorAnglesAndColorsShareNativeUnitsAndKeepAlpha()
    {
        WithCanvas((canvas, first, second) =>
        {
            TweenClip.To(TweenTargets.UiVector2(canvas, second, UiPropertyId.Translate), new Vector2(150, 60), 1)
                .Join(TweenClip.To(TweenTargets.UiVector2(canvas, first, UiPropertyId.Scale), new Vector2(3, 5), 1))
                .Join(TweenClip.To(TweenTargets.UiFloat(canvas, first, UiPropertyId.Rotate), MathF.PI, 1))
                .Join(TweenClip.To(TweenTargets.UiColor(canvas, first, UiPropertyId.BackgroundColor), new Color(0, 0, 0, 0), 1))
                .With(Manual).Play();
            TweenPlugin.Advance(0.5);
            Assert.Equal(100f, Value(canvas, second, 2)); Assert.Equal(40f, Value(canvas, second, 3));
            Assert.Equal(2f, Value(canvas, first, 8)); Assert.Equal(3f, Value(canvas, first, 9));
            Assert.Equal(MathF.PI / 2, Value(canvas, first, 10), 5);
            for (byte channel = 4; channel <= 6; channel++) Assert.Equal(0.735357f, Value(canvas, first, channel), 5);
            Assert.Equal(0.5f, Value(canvas, first, 7));
        });
    }

    [Fact]
    public void PreviewRestoresAuthoredPercentageAndRemovesItsOverride()
    {
        WithCanvas((canvas, _, second) =>
        {
            using (var preview = TweenPreview.Begin(TweenClip.To(TweenTargets.UiFloat(canvas, second, UiPropertyId.Width), 300f, 1, Manual)))
            {
                preview.Seek(0.5); Assert.Equal(250f, Value(canvas, second, 0));
                preview.Seek(0.25); Assert.Equal(225f, Value(canvas, second, 0));
            }
            Assert.True(float.IsNaN(Value(canvas, second, 0)));
            Assert.Equal(0f, Value(canvas, second, 11));
            Change(canvas, 4); Assert.Equal(200f, Value(canvas, second, 12));
        });
    }

    [Theory]
    [InlineData(0, false, false)] [InlineData(0, true, true)]
    [InlineData(1, false, true)] [InlineData(1, true, false)]
    [InlineData(2, false, false)] [InlineData(2, true, true)]
    [InlineData(3, false, true)] [InlineData(3, true, false)]
    public void InvalidatedUiTargetsReleaseCallbacksWhilePausedOrDelayed(byte change, bool paused, bool complete)
    {
        WithCanvas((canvas, first, _) =>
        {
            var handle = TweenClip.To(TweenTargets.UiFloat(canvas, first, UiPropertyId.Opacity), 0f, 1,
                Manual with { Delay = paused ? 0 : 100 }).Play();
            if (paused) handle.Pause();
            int calls = 0;
            var expected = change == 1 ? TweenOutcome.BindingInvalidated : TweenOutcome.TargetDestroyed;
            handle.OnTerminated(result => { Assert.Equal(expected, result.Outcome); calls++; });
            Change(canvas, change);
            if (complete) { handle.Complete(); TweenPlugin.DrainCallbacks(); } else TweenPlugin.Advance(0.1);
            Assert.False(handle.IsActive); Assert.Equal(1, calls); Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void UiBindingsValidateTypeAndShareOwnershipBetweenUniformAndVectorScale()
    {
        WithCanvas((canvas, first, _) =>
        {
            Assert.Equal(TweenError.TypeMismatch, Assert.Throws<TweenException>(() =>
                TweenClip.To(TweenTargets.UiFloat(canvas, first, UiPropertyId.BackgroundColor), 1f, 1, Manual).Play()).Error);
            Assert.Equal(TweenError.InvalidValue, Assert.Throws<TweenException>(() =>
                TweenClip.To(TweenTargets.UiFloat(canvas, first, UiPropertyId.Opacity), -1f, 1, Manual).Play()).Error);
            var a = TweenClip.To(TweenTargets.UiFloat(canvas, first, UiPropertyId.Scale), 2f, 1, Manual).Play();
            var aWait = a.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.25);
            var b = TweenClip.To(TweenTargets.UiVector2(canvas, first, UiPropertyId.Scale), new Vector2(3, 5), 1, Manual).Play();
            TweenPlugin.Advance(0.25);
            Assert.Equal(TweenOutcome.Replaced, aWait.Outcome()); Assert.True(b.IsActive);
        });
    }

    [Fact]
    public void SerializedUiBindingsUseTheSameNativeEvaluator()
    {
        WithCanvas((canvas, first, _) =>
        {
            var clip = TweenClip.To(TweenTarget<float>.Named("opacity"), 0f, 1, Manual);
            var bindings = new TweenBindings().BindTarget("opacity", TweenTargets.UiFloat(canvas, first, UiPropertyId.Opacity));
            TweenClip.Deserialize(clip.Serialize()).Play(bindings);
            TweenPlugin.Advance(0.5); Assert.Equal(0.5f, Value(canvas, first, 1));
        });
    }

    [Fact]
    public void AxisPreviewRestoresPercentageUnitsAndOverridePresence()
    {
        WithCanvas((canvas, _, second) =>
        {
            var source = TweenTargets.UiVector2(canvas, second, UiPropertyId.Translate);
            var x = TweenClip.To(TweenTargets.Axis(source, TweenAxis.X), 100f, 1, Manual);
            using (var preview = TweenPreview.Begin(x)) { preview.Seek(0.5); Assert.Equal(75f, Value(canvas, second, 2)); }
            Assert.True(float.IsNaN(Value(canvas, second, 2)));
            var a = x.Play(); TweenPlugin.Advance(0.25);
            var aWait = a.WaitAsync(TestContext.Current.CancellationToken);
            var b = TweenClip.To(TweenTargets.Axis(source, TweenAxis.Y), 100f, 1, Manual).Play();
            TweenPlugin.Advance(0.25);
            Assert.Equal(TweenOutcome.Replaced, aWait.Outcome());
            Assert.True(b.IsActive);
        });
    }

    [Fact]
    public void ExplicitStartsWorkForScalarVectorAndColor()
    {
        WithCanvas((canvas, first, _) =>
        {
            TweenClip.FromTo(TweenTargets.UiFloat(canvas, first, UiPropertyId.Width), 20f, 40f, 1)
                .Join(TweenClip.FromTo(TweenTargets.UiVector2(canvas, first, UiPropertyId.Translate), new Vector2(2, 4), new Vector2(6, 8), 1))
                .Join(TweenClip.FromTo(TweenTargets.UiColor(canvas, first, UiPropertyId.BackgroundColor), new Color(1, 0, 0, 0.25f), new Color(1, 1, 1, 0.75f), 1))
                .With(Manual).Play();
            TweenPlugin.Advance(0.5);
            Assert.Equal(30f, Value(canvas, first, 0));
            Assert.Equal(4f, Value(canvas, first, 2)); Assert.Equal(6f, Value(canvas, first, 3));
            Assert.Equal(1f, Value(canvas, first, 4), 5);
            Assert.Equal(0.735357f, Value(canvas, first, 5), 5); Assert.Equal(0.5f, Value(canvas, first, 7));
        });
    }

    [Fact]
    public void ExplicitStartCanReplaceAKeywordAndRestoreItAfterPreview()
    {
        WithCanvas((canvas, first, _) =>
        {
            var target = TweenTargets.UiFloat(canvas, first, UiPropertyId.MaxWidth);
            var clip = TweenClip.FromTo(target, 20f, 40f, 1).Append(TweenClip.To(target, 80f, 1)).With(Manual);
            using (var preview = TweenPreview.Begin(clip))
            {
                preview.Seek(1.5); Assert.Equal(60f, Value(canvas, first, 13));
                preview.Seek(0.25); Assert.Equal(25f, Value(canvas, first, 13));
            }
            Assert.True(float.IsNaN(Value(canvas, first, 13)));
            clip.Play(); TweenPlugin.Advance(1.5); Assert.Equal(60f, Value(canvas, first, 13));
        });
    }

    [Fact]
    public void ImagePositionsCaptureFittedSizesAndRestorePercentages()
    {
        WithCanvas((canvas, first, _) =>
        {
            Change(canvas, 5);
            var get = NativeTestFixtures.acacia_test_tween_ui_element;
            var image = new UiElementId(get(canvas.Inner.Bits, 2, 0), (uint)get(canvas.Inner.Bits, 2, 1));
            var objectTarget = TweenTargets.UiVector2(canvas, image, UiPropertyId.ObjectPosition);
            var backgroundTarget = TweenTargets.UiVector2(canvas, first, UiPropertyId.BackgroundPosition);
            var clip = TweenClip.To(objectTarget, new Vector2(20, 20), 1)
                .Join(TweenClip.To(backgroundTarget, Vector2.Zero, 1)).With(Manual);
            using (var preview = TweenPreview.Begin(clip))
            {
                preview.Seek(0.5);
                Assert.Equal(10f, Value(canvas, image, 16)); Assert.Equal(18.75f, Value(canvas, image, 17));
                Assert.Equal(25f, Value(canvas, first, 14)); Assert.Equal(12.5f, Value(canvas, first, 15));
            }
            Assert.True(float.IsNaN(Value(canvas, image, 16)));
            Assert.True(float.IsNaN(Value(canvas, first, 14)));
            var delayed = TweenClip.Delay(1).Append(TweenClip.To(objectTarget, new Vector2(40, 20), 1)).With(Manual).Play();
            TweenPlugin.Advance(0.5);
            Change(canvas, 6);
            TweenPlugin.Advance(1);
            Assert.Equal(30f, Value(canvas, image, 16)); Assert.Equal(10f, Value(canvas, image, 17));
            delayed.Complete();
        });
    }

    [Fact]
    public void ConvenienceTweenUiMethodsAnimateFloatVectorColorAndStroke()
    {
        WithCanvas((canvas, first, second) =>
        {
            int completed = 0;
            Tween.UiFloat(canvas, first, UiPropertyId.WebkitTextStrokeWidth, 4f, 1, Manual);
            Tween.UiVector2(canvas, second, UiPropertyId.Translate, new Vector2(150, 60), 1, Manual);
            Tween.UiColor(canvas, first, UiPropertyId.Fill, new Color(1, 0, 0, 1), 1, Manual)
                .OnComplete(() => completed++);

            TweenPlugin.Advance(0.5);
            Assert.Equal(2f, Value(canvas, first, 36), 5);
            Assert.Equal(100f, Value(canvas, second, 2), 5);
            Assert.Equal(40f, Value(canvas, second, 3), 5);
            Assert.Equal(0.735357f, Value(canvas, first, 32), 5);
            Assert.Equal(0.5f, Value(canvas, first, 35), 5);

            TweenPlugin.Advance(0.5);
            Assert.Equal(1f, Value(canvas, first, 35), 5);
            Assert.Equal(1, completed);
        });
    }

    [Fact]
    public void CanvasClockDefaultsBySpaceAndSupportsOverrideAndReset()
    {
        WithCanvas((canvas, _, _) =>
        {
            var ui = new UICanvas(canvas);
            Assert.Null(ui.Clock);
            Assert.Equal(Time.RealClock, ui.EffectiveClock);

            ui.Clock = "ui";
            Assert.Equal("ui", ui.Clock);
            Assert.Equal("ui", ui.EffectiveClock);

            Assert.Throws<ArgumentException>(() => ui.Clock = " ui");

            ui.Clock = null;
            Assert.Null(ui.Clock);
            Assert.Equal(Time.RealClock, ui.EffectiveClock);
        });
    }

    [Fact]
    public void UiMaterialTargetsAnimateReadAndRestoreInPreview()
    {
        WithCanvas((canvas, first, _) =>
        {
            var mix = TweenTargets.UiMaterialFloat(canvas, first, "mix");
            var uv = TweenTargets.UiMaterialVector2(canvas, first, "uv_scale");
            var offset = TweenTargets.UiMaterialVector3(canvas, first, "offset");
            var bounds = TweenTargets.UiMaterialVector4(canvas, first, "bounds");
            var tint = TweenTargets.UiMaterialColor(canvas, first, "tint");
            var previewClip = TweenClip.To(mix, 0.8f, 1, Manual);
            using (var preview = TweenPreview.Begin(previewClip))
            {
                preview.Seek(0.5);
                Assert.Equal(0.5f, Value(canvas, first, 18), 4);
            }
            Assert.Equal(0.2f, Value(canvas, first, 18), 4);

            TweenClip.To(mix, 0.8f, 1)
                .Join(TweenClip.To(uv, new Vector2(6f, 7f), 1))
                .Join(TweenClip.To(offset, new Vector3(3f, 4f, 5f), 1))
                .Join(TweenClip.To(bounds, new Vector4(0.5f, 0.6f, 0.7f, 0.8f), 1))
                .Join(TweenClip.To(tint, new Color(0, 0, 0, 0), 1))
                .With(Manual).Play();
            TweenPlugin.Advance(0.5);
            Assert.Equal(0.5f, Value(canvas, first, 18), 4);
            Assert.Equal(4f, Value(canvas, first, 19), 4);
            Assert.Equal(5f, Value(canvas, first, 20), 4);
            Assert.Equal(2f, Value(canvas, first, 21), 4);
            Assert.Equal(3f, Value(canvas, first, 22), 4);
            Assert.Equal(4f, Value(canvas, first, 23), 4);
            Assert.Equal(0.3f, Value(canvas, first, 24), 4);
            Assert.Equal(0.6f, Value(canvas, first, 27), 4);
            Assert.Equal(0.735357f, Value(canvas, first, 28), 5);
            Assert.Equal(0.5f, Value(canvas, first, 31), 4);
        });
    }

    private static float Value(EntityRef canvas, UiElementId element, byte field) => NativeTestFixtures.acacia_test_tween_ui_value(canvas.Inner.Bits, element.Slot, element.Generation, field);
    private static void Change(EntityRef canvas, byte change) => Assert.Equal((byte)1, NativeTestFixtures.acacia_test_tween_ui_change(canvas.Inner.Bits, change));
    private static void WithCanvas(Action<EntityRef, UiElementId, UiElementId> action)
    {
        if (!NativeFfiFixture.IsAvailable("tween UI adapters", "acacia_test_tween_ui_install", "acacia_test_world_install")) return;
        ulong world = NativeTestFixtures.acacia_test_world_install(); Assert.NotEqual(0ul, world);
        try
        {
            ulong canvas = NativeTestFixtures.acacia_test_tween_ui_install(); Assert.NotEqual(0ul, canvas);
            var get = NativeTestFixtures.acacia_test_tween_ui_element;
            action(new EntityRef(new Entity { Bits = canvas }), new(get(canvas, 0, 0), (uint)get(canvas, 0, 1)), new(get(canvas, 1, 0), (uint)get(canvas, 1, 1)));
        }
        finally { TweenPlugin.Reset(); Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world)); }
    }
}
