using System.Numerics;
using System.Runtime.CompilerServices;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenPreviewTests
{
    [Fact]
    public void PreviewDisposalAfterWorldTeardownNeedsNoActiveWorld()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "native tween preview",
                "acacia_tween_preview_begin",
                "acacia_test_world_install"
            )
        )
            return;
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        TweenPreview? preview = null;
        try
        {
            var entity = Entity();
            preview = TweenPreview.Begin(TweenClip.To(TweenTargets.LocalPosition3D(entity), Vector3.One, 1));
            preview.Seek(0.5);
        }
        finally
        {
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
        preview!.Dispose();
        preview.Dispose();
    }

    [Fact]
    public void ScrubbingUsesNativeTimelineAndDisposeRestoresWithoutCallbacks()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            var transform = new Transform3D(entity);
            transform.LocalPosition = Vector3.UnitX * 4;
            var target = TweenTargets.LocalPosition3D(entity);
            var clip = TweenClip
                .To(target, Vector3.UnitX * 10, 1)
                .Append(TweenClip.To(target, Vector3.UnitX * 20, 1))
                .Append(TweenClip.Callback(() => throw new Exception("Preview must be silent.")))
                .Append(TweenClip.Callback("not bound"));
            using (var preview = TweenPreview.Begin(clip))
            {
                Assert.Equal(4, transform.LocalPosition.X);
                foreach (var (time, x) in new[] { (1.5, 15f), (0.5, 7f), (2.0, 20f), (0.0, 4f) })
                {
                    preview.Seek(time);
                    Assert.Equal(x, transform.LocalPosition.X);
                }
                Assert.Equal(0u, Tween.ActiveCount);
                Assert.Equal(0, TweenCallbackRegistry.LiveCount);
                preview.Seek(1.5);
            }
            Assert.Equal(4, transform.LocalPosition.X);
        });
    }

    [Fact]
    public void SerializedPreviewResolvesTargetsAndDoesNotRequireCallbackBindings()
    {
        WithWorld(() =>
        {
            var clip = TweenClip.Deserialize(
                File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures/tween-clip.json"))
            );
            var entity = Entity();
            var bindings = new TweenBindings().BindTarget("position", TweenTargets.LocalPosition3D(entity));
            using var preview = TweenPreview.Begin(clip, bindings);
            preview.Seek(1.75);
            Assert.Equal(11.5f, new Transform3D(entity).LocalPosition.X);
            preview.Restore();
            preview.Restore();
            Assert.Equal(0, new Transform3D(entity).LocalPosition.X);
            Assert.Throws<ObjectDisposedException>(() => preview.Seek(0));
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void PreviewRejectsLiveOwnersAndResetRestoresParentAndChildFields()
    {
        WithWorld(() =>
        {
            var parent = Entity();
            var child = Entity();
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_set_parent(child.Inner, parent.Inner));
            var parentTransform = new Transform3D(parent);
            var childTransform = new Transform3D(child);
            parentTransform.LocalPosition = Vector3.UnitX * 4;
            childTransform.LocalPosition = Vector3.UnitX;
            childTransform.LocalScale = new(2, 3, 4);
            var clip = TweenClip
                .To(TweenTargets.WorldPosition3D(child), Vector3.UnitX * 15, 1)
                .Join(TweenClip.To(TweenTargets.LocalPosition3D(parent), Vector3.UnitX * 14, 1))
                .Join(TweenClip.To(TweenTargets.UniformScale3D(child), 8, 1));
            var live = clip.Play();
            Assert.Throws<TweenException>(() => TweenPreview.Begin(clip));
            live.Kill();
            using var preview = TweenPreview.Begin(clip);
            Assert.Throws<TweenException>(() => clip.Play());
            preview.Seek(0.5);
            Assert.Equal(9, parentTransform.LocalPosition.X);
            Assert.Equal(1, childTransform.LocalPosition.X);
            TweenPlugin.Reset();
            Assert.Equal(4, parentTransform.LocalPosition.X);
            Assert.Equal(1, childTransform.LocalPosition.X);
            Assert.Equal(new Vector3(2, 3, 4), childTransform.LocalScale);
        });
    }

    [Fact]
    public void AbandonedPreviewRestoresOnNextNativeAdvance()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            var weak = AbandonPreview(entity);
            Assert.Equal(5, new Transform3D(entity).LocalPosition.X);
            GC.Collect();
            GC.WaitForPendingFinalizers();
            GC.Collect();
            Assert.False(weak.IsAlive);
            TweenPlugin.Advance(0);
            Assert.Equal(0, new Transform3D(entity).LocalPosition.X);
        });
    }

    [MethodImpl(MethodImplOptions.NoInlining)]
    private static WeakReference AbandonPreview(EntityRef entity)
    {
        var preview = TweenPreview.Begin(TweenClip.To(TweenTargets.LocalPosition3D(entity), Vector3.UnitX * 10, 1));
        preview.Seek(0.5);
        return new WeakReference(preview);
    }

    private static EntityRef Entity() => new(NativeMethods.acacia_node_create_with_dimension(2));

    private static void WithWorld(Action action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "native tween preview",
                "acacia_tween_preview_begin",
                "acacia_test_world_install"
            )
        )
            return;
        TweenCallbackRegistry.Clear();
        ulong world = NativeTestFixtures.acacia_test_world_install();
        Assert.NotEqual(0ul, world);
        try
        {
            action();
        }
        finally
        {
            TweenPlugin.Reset();
            Assert.Equal((byte)1, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }
}
