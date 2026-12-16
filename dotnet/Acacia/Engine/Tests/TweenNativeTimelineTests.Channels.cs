using System.Numerics;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class TweenNativeTimelineTests
{
    [Fact]
    public void AxisAndUniformTargetsPreserveValuesAndShareFieldOwnership()
    {
        WithWorld(() =>
        {
            var entity = Entity();
            var source = TweenTargets.LocalScale3D(entity);
            var x = TweenClip.To(TweenTargets.Axis(source, TweenAxis.X), 3f, 1, Manual).Play();
            var xWait = x.WaitAsync(TestContext.Current.CancellationToken);
            var y = TweenClip.To(TweenTargets.Axis(source, TweenAxis.Y), 5f, 1, Manual).Play();
            var yWait = y.WaitAsync(TestContext.Current.CancellationToken);
            TweenPlugin.Advance(0.5);
            Assert.Equal(new Vector3(2, 3, 1), new Transform3D(entity).LocalScale);
            Assert.True(x.IsActive && y.IsActive);
            var uniform = TweenClip.To(TweenTargets.UniformScale3D(entity), 4f, 1, Manual).Play();
            TweenPlugin.Advance(0);
            Assert.Equal(TweenOutcome.Replaced, xWait.Outcome());
            Assert.Equal(TweenOutcome.Replaced, yWait.Outcome());
            TweenPlugin.Advance(0.5);
            Assert.Equal(new Vector3(3), new Transform3D(entity).LocalScale);
            uniform.Complete();
            Assert.Equal(new Vector3(4), new Transform3D(entity).LocalScale);
            var named = TweenTargets.Axis(TweenTarget<Vector3>.Named("position"), TweenAxis.Z);
            TweenClip
                .To(named, 8f, 1, Manual)
                .Play(new TweenBindings().BindTarget("position", TweenTargets.LocalPosition3D(entity)));
            TweenPlugin.Advance(0.5);
            Assert.Equal(new Vector3(0, 0, 4), new Transform3D(entity).LocalPosition);
            Assert.Throws<TweenException>(() => TweenTargets.Axis(TweenTarget<Vector2>.Named("two"), TweenAxis.Z));
        });
    }

    [Fact]
    public void WorldAxesUseRotatedParentsAndConservativeLocalOwnership()
    {
        WithWorld(() =>
        {
            var parent = Entity();
            var child = Entity();
            new Transform3D(parent).LocalRotation = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.PI / 2);
            Assert.Equal(StatusCode.Ok, NativeMethods.acacia_entity_set_parent(child.Inner, parent.Inner));
            var source = TweenTargets.WorldPosition3D(child);
            var x = TweenClip.To(TweenTargets.Axis(source, TweenAxis.X), 10f, 1, Manual).Play();
            var y = TweenClip.To(TweenTargets.Axis(source, TweenAxis.Y), 20f, 1, Manual).Play();
            TweenPlugin.Advance(0.5);
            Assert.True(Vector3.Distance(new Vector3(10, -5, 0), new Transform3D(child).LocalPosition) < 0.0001f);
            Assert.True(x.IsActive && y.IsActive);
            TweenClip.To(TweenTargets.Axis(TweenTargets.LocalPosition3D(child), TweenAxis.Y), 1f, 1, Manual).Play();
            TweenPlugin.Advance(0);
            Assert.False(x.IsActive || y.IsActive);
        });
    }
}
