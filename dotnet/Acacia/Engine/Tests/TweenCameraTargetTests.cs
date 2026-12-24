using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Curves;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenCameraTargetTests
{
    private static readonly TweenSettings Manual = new() { Clock = TweenClock.Manual };

    [Theory]
    [InlineData((byte)0)]
    [InlineData((byte)1)]
    [InlineData((byte)2)]
    public void OvershootingEaseKeepsValidCameraTweensAlive(byte kind)
    {
        WithCamera(kind, entity =>
        {
            var camera = kind == 2 ? CameraRef.From(new Camera2D(entity)) : CameraRef.From(new Camera3D(entity));
            var target =
                kind == 0 ? TweenTargets.CameraFieldOfView(camera) : TweenTargets.CameraOrthographicSize(camera);
            float end = kind == 0 ? 3f : 0.1f;
            int completions = 0;
            var handle = TweenClip
                .To(target, end, 1, Manual with { Ease = Ease.Back(EaseDirection.Out, 2) })
                .Play()
                .OnComplete(() => completions++);
            TweenPlugin.Advance(0.5);
            Assert.True(handle.IsActive);
            if (kind == 0)
                Assert.Equal(MathF.BitDecrement(MathF.PI), new Camera3D(entity).Lens.FieldOfView);
            else if (kind == 2)
                Assert.True(float.IsFinite(NativeTestFixtures.acacia_test_tween_camera_zoom(entity.Bits)));
            TweenPlugin.Advance(0.5);
            Assert.False(handle.IsActive);
            Assert.Equal(1, completions);
            if (kind == 0)
                Assert.Equal(end, new Camera3D(entity).Lens.FieldOfView);
            else if (kind == 1)
                Assert.Equal(end, new Camera3D(entity).OrthographicSize, 5);
            else
                Assert.Equal(30f, NativeTestFixtures.acacia_test_tween_camera_zoom(entity.Bits), 3);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void FieldOfViewSequencesUseRadiansAndCaptureOnActivation(bool small)
    {
        WithCamera(0, entity =>
        {
            var camera = new Camera3D(entity);
            var target = TweenTargets.CameraFieldOfView(CameraRef.From(camera));
            int calls = 0;
            var handle = TweenClip
                .To(target, 2f, 1)
                .Append(TweenClip.To(target, 1f, 1))
                .With(Manual)
                .Play()
                .OnComplete(() => calls++);
            if (small)
                for (int i = 0; i < 6; i++)
                    TweenPlugin.Advance(0.25);
            else
                TweenPlugin.Advance(1.5);
            Assert.Equal(1.5f, camera.Lens.FieldOfView);
            TweenPlugin.Advance(0.5);
            Assert.False(handle.IsActive);
            Assert.Equal(1f, camera.Lens.FieldOfView);
            Assert.Equal(1, calls);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void OrthographicSizeUsesFullHeightAndPreservesAspectAndDepth()
    {
        WithCamera(1, entity =>
        {
            var camera = new Camera3D(entity);
            var handle = TweenClip
                .To(TweenTargets.CameraOrthographicSize(CameraRef.From(camera)), 8f, 1, Manual)
                .Play();
            TweenPlugin.Advance(0.5);
            Assert.Equal(6f, camera.OrthographicSize);
            Assert.Equal(2f, camera.Aspect);
            Assert.Equal(0.5f, camera.Lens.NearClip);
            Assert.Equal(500f, camera.Lens.FarClip);
            handle.Complete();
            TweenPlugin.DrainCallbacks();
            Assert.Equal(8f, camera.OrthographicSize);
        });
    }

    [Fact]
    public void Camera2DSizeUsesViewportUnitsAndPreviewRestoresZoomAcrossResize()
    {
        WithCamera(2, entity =>
        {
            var camera = new Camera2D(entity);
            var clip = TweenClip.To(TweenTargets.CameraOrthographicSize(CameraRef.From(camera)), 6f, 1, Manual);
            using (var preview = TweenPreview.Begin(clip))
            {
                preview.Seek(0.5);
                Assert.Equal(2f / 3f, NativeTestFixtures.acacia_test_tween_camera_zoom(entity.Bits), 5);
                Assert.Equal((byte)1, NativeTestFixtures.acacia_test_tween_camera_resize(800, 1200));
            }
            Assert.Equal(1f, NativeTestFixtures.acacia_test_tween_camera_zoom(entity.Bits));
            var handle = clip.With(Manual with { Delay = 1 }).Play();
            handle.Seek(1.5);
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_tween_camera_resize(800, 600));
            handle.Seek(0);
            Assert.Equal(1f, NativeTestFixtures.acacia_test_tween_camera_zoom(entity.Bits));
        });
    }

    [Theory]
    [InlineData(false, false)]
    [InlineData(true, false)]
    [InlineData(false, true)]
    [InlineData(true, true)]
    public void ProjectionChangesInvalidatePausedAndDelayedPlaybackWithMatchingOutcomes(bool paused, bool complete)
    {
        WithCamera(0, entity =>
        {
            var camera = new Camera3D(entity);
            var handle = TweenClip
                .To(
                    TweenTargets.CameraFieldOfView(CameraRef.From(camera)),
                    2f,
                    1,
                    Manual with
                    {
                        Delay = paused ? 0 : 100,
                    }
                )
                .Play();
            int calls = 0;
            handle.OnTerminated(result =>
            {
                Assert.Equal(TweenOutcome.BindingInvalidated, result.Outcome);
                calls++;
            });
            if (paused)
                handle.Pause();
            camera.ProjectionType = ProjectionType.Orthographic;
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
        });
    }

    [Fact]
    public void CameraTargetsParticipateInReplacementAndEntityKillAll()
    {
        WithCamera(0, entity =>
        {
            var camera = new Camera3D(entity);
            var target = TweenTargets.CameraFieldOfView(CameraRef.From(camera));
            var first = TweenClip.To(target, 2f, 1, Manual).Play();
            var firstWait = first.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.25);
            var second = TweenClip.To(target, 1f, 1, Manual).Play();
            var secondWait = second.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.25);
            Assert.Equal(TweenOutcome.Replaced, firstWait.Outcome());
            Tween.KillAll(entity);
            TweenPlugin.DrainCallbacks();
            Assert.Equal(TweenOutcome.Killed, secondWait.Outcome());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void DestroyedCameraTerminatesDelayedPlaybackAndReleasesCallbacks()
    {
        WithCamera(0, entity =>
        {
            var target = TweenTargets.CameraFieldOfView(CameraRef.From(new Camera3D(entity)));
            var handle = TweenClip.To(target, 2f, 1, Manual with { Delay = 100 }).Play();
            int calls = 0;
            handle.OnTerminated(result =>
            {
                Assert.Equal(TweenOutcome.TargetDestroyed, result.Outcome);
                calls++;
            });
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_destroy(entity));
            TweenPlugin.Advance(0.1);
            Assert.False(handle.IsActive);
            Assert.Equal(1, calls);
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void CameraValidationRejectsWrongProjectionAndOutOfRangeFieldOfView()
    {
        WithCamera(0, entity =>
        {
            var camera = CameraRef.From(new Camera3D(entity));
            foreach (float invalid in new[] { 0f, -1f, MathF.PI, 4f })
                Assert.Equal(
                    TweenError.InvalidValue,
                    Assert
                        .Throws<TweenException>(() =>
                            TweenClip.To(TweenTargets.CameraFieldOfView(camera), invalid, 1, Manual).Play()
                        )
                        .Error
                );
            Assert.Equal(
                TweenError.MissingBinding,
                Assert
                    .Throws<TweenException>(() =>
                        TweenClip.To(TweenTargets.CameraOrthographicSize(camera), 10f, 1, Manual).Play()
                    )
                    .Error
            );
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    private static void WithCamera(byte kind, Action<Entity> action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "tween camera adapters",
                "acacia_test_tween_camera_create",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            ulong entity = NativeTestFixtures.acacia_test_tween_camera_create(kind);
            Assert.NotEqual(0ul, entity);
            action(new Entity(entity));
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
