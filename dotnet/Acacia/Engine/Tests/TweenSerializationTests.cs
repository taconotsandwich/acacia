using System.Numerics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Acacia.Engine.Curves;
using Acacia.Engine.Tweening;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class TweenSerializationTests
{
    private static byte[] Fixture =>
        File.ReadAllBytes(Path.Combine(AppContext.BaseDirectory, "Fixtures/tween-clip.json"));

    [Fact]
    public void DefinitionValidationDoesNotRequireAnActiveWorld()
    {
        if (!NativeFfiFixture.IsAvailable("serialized tween clips", "acacia_tween_clip_validate_definition"))
            return;
        Assert.Equal(2.5, TweenClip.Deserialize(Fixture).Duration);
        var clip = TweenClip
            .FromTo(
                TweenTarget<Quaternion>.Named("rotation"),
                Quaternion.Identity,
                Quaternion.CreateFromAxisAngle(Vector3.UnitY, 1),
                2
            )
            .With(new() { Repeat = TweenRepeat.Yoyo(2), Ease = Ease.Elastic(EaseDirection.Out, 1, 0.3f) });
        Assert.Equal(8, TweenClip.Deserialize(clip.Serialize()).Duration);
    }

    [Fact]
    public void RustSerializedGraphRoundTripsThroughCSharpAndTheNativeEvaluator()
    {
        WithWorld(() =>
        {
            var clip = TweenClip.Deserialize(Fixture);
            Assert.Equal(2.5, clip.Duration);
            var roundtrip = TweenClip.Deserialize(clip.Serialize());
            Assert.Equal(3.5, roundtrip.Join(TweenClip.Delay(2)).Duration);
            Assert.Equal(2.5, roundtrip.Duration);
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            int arrived = 0;
            var bindings = new TweenBindings()
                .BindTarget("position", TweenTargets.LocalPosition3D(entity))
                .BindCallback("arrived", () => arrived++);
            var handle = roundtrip.Play(bindings);
            var handleWait = handle.WaitAsync(TestContext.Current.CancellationToken);
            foreach (var (delta, x) in new[] { (0.5, 2.5f), (1.25, 11.5f), (0.75, 10f) })
            {
                TweenPlugin.Advance(delta);
                Assert.Equal(x, new Transform3D(entity).LocalPosition.X);
            }
            Assert.Equal(1, arrived);
            Assert.Equal(TweenOutcome.Completed, handleWait.Outcome());
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    [Fact]
    public void SerializationKeepsNamesAndRejectsLiveReferencesAndDelegates()
    {
        WithWorld(() =>
        {
            var named = TweenTargets.Axis(TweenTarget<Vector3>.Named("position"), TweenAxis.Y);
            var clip = TweenClip.To(named, 5, 1).Append(TweenClip.Callback("event"));
            byte[] bytes = clip.Serialize();
            var restored = TweenClip.Deserialize(bytes);
            Assert.Equal(1, restored.Duration);
            using var document = JsonDocument.Parse(bytes);
            Assert.Contains("position", document.RootElement.ToString());
            Assert.DoesNotContain("entity", document.RootElement.ToString());
            var entity = new EntityRef(NativeMethods.acacia_node_create_with_dimension(2));
            Assert.Throws<TweenException>(() =>
                TweenClip.To(TweenTargets.LocalPosition3D(entity), Vector3.One, 1).Serialize()
            );
            Assert.Throws<TweenException>(() => TweenClip.Callback(() => { }).Serialize());
            var malformed = JsonNode.Parse(Fixture)!;
            malformed["nodes"]![0]!["join_at"] = 5;
            Assert.Throws<TweenException>(() => TweenClip.Deserialize(JsonSerializer.SerializeToUtf8Bytes(malformed)));
            malformed = JsonNode.Parse(Fixture)!;
            malformed["nodes"]![1]!["target"] = JsonNode.Parse("{\"entity\":4294967297,\"transform\":1}");
            Assert.Throws<TweenException>(() => TweenClip.Deserialize(JsonSerializer.SerializeToUtf8Bytes(malformed)));
            Assert.Equal(0, TweenCallbackRegistry.LiveCount);
        });
    }

    private static void WithWorld(Action action)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "serialized tween clips",
                "acacia_tween_clip_validate_definition",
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
