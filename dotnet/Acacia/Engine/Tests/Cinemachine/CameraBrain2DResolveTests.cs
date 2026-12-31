using System.Numerics;
using Acacia.Editor.Testing;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras2D;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering2D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public class CameraBrain2DResolveTests : IDisposable
{
    /// <summary>
    /// Forgets the epochs that <see cref="DetachedScripts"/> answered with, far above those of a native world.
    /// </summary>
    public void Dispose() => ScriptOwnerCache.EvictAll();

    private static CameraState2D StateAt(Vector2 position) =>
        new()
        {
            Position = position,
            Rotation = 0f,
            Zoom = 1f,
            BackgroundColor = Color.Black,
        };

    private static CameraCandidate2D Candidate(int priority, ulong entityBits, Vector2 position) =>
        new(priority, new Entity(entityBits), StateAt(position));

    // The brain's blend configuration lives in woven blob-backed fields, so a
    // detached brain is built through the test blob harness and every config
    // field Resolve validates is assigned explicitly (a detached blob starts
    // zeroed; attach-time schema defaults do not apply here).
    private static CameraBrain2D MakeBrain(float blendDuration, Ease ease = default)
    {
        var brain = DetachedScripts.Create<CameraBrain2D>();
        brain.DefaultBlendDuration = blendDuration;
        brain.DefaultBlendEase = ease;
        brain.ChannelMask = CameraChannel.Default;
        return brain;
    }

    [Fact]
    public void Resolve_TiedMaxPriority_SelectsLowestEntity_Deterministically()
    {
        var brain = MakeBrain(0f);
        var candidates = new List<CameraCandidate2D>
        {
            Candidate(10, 40, new Vector2(40, 0)),
            Candidate(10, 10, new Vector2(10, 0)),
            Candidate(10, 20, new Vector2(20, 0)),
        };

        for (int frame = 0; frame < 20; frame++)
        {
            CameraState2D output = brain.Resolve(candidates, 0.016f);
            Assert.Equal(new Entity(10UL), brain.ActiveCamera);
            Assert.Equal(new Vector2(10, 0), output.Position);
        }
    }

    [Fact]
    public void Resolve_NoCandidates_ReturnsSafeStateAndNeverThrows()
    {
        var brain = new CameraBrain2D();

        CameraState2D output = default;
        var ex = Record.Exception(() =>
        {
            for (int i = 0; i < 10; i++)
                output = brain.Resolve(new List<CameraCandidate2D>(), 0.016f);
        });

        Assert.Null(ex);
        Assert.False(brain.IsBlending);
        Assert.Equal(default, brain.ActiveCamera);
        Assert.Equal(CameraState2D.Default.Position, output.Position);
        Assert.Equal(CameraState2D.Default.Zoom, output.Zoom);
    }

    [Fact]
    public void Resolve_InterruptMidBlend_IsContinuous_NoPop()
    {
        const float dt = 0.1f;
        const float duration = 1.0f;

        var a = new Vector2(0, 0);
        var b = new Vector2(10, 0);
        var c = new Vector2(-20, 5);

        var brain = MakeBrain(duration);

        var aOnly = new List<CameraCandidate2D> { Candidate(10, 1, a) };
        var withB = new List<CameraCandidate2D> { Candidate(10, 1, a), Candidate(20, 2, b) };
        var withC = new List<CameraCandidate2D> { Candidate(10, 1, a), Candidate(20, 2, b), Candidate(30, 3, c) };

        CameraState2D s0 = brain.Resolve(aOnly, dt);
        Assert.Equal(a, s0.Position);
        Assert.False(brain.IsBlending);

        Vector2 lastPos = a;
        for (int i = 0; i < 5; i++)
            lastPos = brain.Resolve(withB, dt).Position;

        Assert.Equal(new Vector2(5f, 0f), lastPos);

        CameraState2D afterInterrupt = brain.Resolve(withC, dt);
        Assert.Equal(new Entity(3UL), brain.ActiveCamera);

        Vector2 expectedAfter = Vector2.Lerp(lastPos, c, dt / duration);
        Assert.Equal(expectedAfter.X, afterInterrupt.Position.X, 4);
        Assert.Equal(expectedAfter.Y, afterInterrupt.Position.Y, 4);
    }

    // Same live VCam that merely moves must track exactly and never perpetually blend
    // (2D twin of the CameraBrain3D regression).
    [Fact]
    public void Resolve_SameLiveVCamMoving_TracksExactly_NeverPerpetuallyBlends()
    {
        const float dt = 0.1f;
        var brain = MakeBrain(1.0f);

        CameraState2D s0 = brain.Resolve(new List<CameraCandidate2D> { Candidate(10, 1, new Vector2(0, 0)) }, dt);
        Assert.Equal(0f, s0.Position.X);
        Assert.False(brain.IsBlending);

        for (int i = 1; i <= 30; i++)
        {
            CameraState2D s = brain.Resolve(new List<CameraCandidate2D> { Candidate(10, 1, new Vector2(i, 0)) }, dt);
            Assert.Equal(new Entity(1UL), brain.ActiveCamera);
            Assert.False(brain.IsBlending);
            Assert.Equal((float)i, s.Position.X, 4);
        }
    }

    [Fact]
    public void ResolveAndWrite_OvershootingEases_SaturateZoomWhenWritingNativeCamera2D()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "2D camera brain overshoot",
                "acacia_script_harness_install",
                "acacia_script_harness_uninstall",
                "acacia_script_harness_add_component",
                "acacia_node_create_with_dimension",
                "acacia_camera2d_get",
                "acacia_camera2d_set"
            )
        )
            return;

        float minPositive = BitConverter.UInt32BitsToSingle(0x0080_0000u);
        Ease[] eases = [Ease.InBack, Ease.OutBack, Ease.InElastic, Ease.OutElastic];
        const float dt = 1f / 30f;

        foreach (Ease ease in eases)
        {
            using var harness = new ScriptHarness();

            Node brainNode = World.CreateNode(NodeDimension.D2);
            Camera2D camera = harness.AddComponent<Camera2D>(brainNode);
            var brain = DetachedScripts.Create<CameraBrain2D>(brainNode.Entity.Bits);
            brain.Transform2D = Transform2D.For(brainNode.Entity);
            brain.DefaultBlendDuration = 1.0f;
            brain.DefaultBlendEase = ease;
            brain.ChannelMask = CameraChannel.Default;

            Node vcamANode = World.CreateNode(NodeDimension.D2);
            var vcamA = DetachedScripts.Create<VirtualCamera2D>(vcamANode.Entity.Bits);
            vcamA.Transform2D = Transform2D.For(vcamANode.Entity);
            vcamA.OutputChannel = CameraChannel.Default;
            vcamA.Priority = 10;
            vcamA.Zoom = 0.2f;
            vcamA.BackgroundColor = Color.Black;

            Node vcamBNode = World.CreateNode(NodeDimension.D2);
            var vcamB = DetachedScripts.Create<VirtualCamera2D>(vcamBNode.Entity.Bits);
            vcamB.Transform2D = Transform2D.For(vcamBNode.Entity);
            vcamB.OutputChannel = CameraChannel.Default;
            vcamB.Priority = 20;
            vcamB.Zoom = 20f;
            vcamB.BackgroundColor = Color.White;

            CameraCandidate2D candA = new(vcamA.Priority, vcamA.Entity, vcamA.Evaluate());
            CameraCandidate2D candB = new(vcamB.Priority, vcamB.Entity, vcamB.Evaluate());

            CameraState2D first = brain.Resolve([candA], dt);
            brain.WriteToCamera(first);
            Assert.Equal(0.2f, camera.Zoom, 4);

            bool hitFloor = false;
            for (int frame = 0; frame < 35; frame++)
            {
                CameraState2D output = brain.Resolve([candA, candB], dt);
                brain.WriteToCamera(output);
                float zoom = camera.Zoom;
                Assert.True(float.IsFinite(zoom) && zoom > 0f);
                if (zoom == minPositive)
                    hitFloor = true;
            }
            Assert.Equal(20f, camera.Zoom, 4);

            // Blend back down to 0.2 so OutBack/OutElastic also overshoot below zero.
            CameraCandidate2D candBLower = new(5, vcamB.Entity, vcamB.Evaluate());
            for (int frame = 0; frame < 35; frame++)
            {
                CameraState2D output = brain.Resolve([candA, candBLower], dt);
                brain.WriteToCamera(output);
                float zoom = camera.Zoom;
                Assert.True(float.IsFinite(zoom) && zoom > 0f);
                if (zoom == minPositive)
                    hitFloor = true;
            }

            Assert.True(hitFloor, $"{ease} should saturate at the positive zoom floor");
            Assert.Equal(0.2f, camera.Zoom, 4);
        }
    }
}
