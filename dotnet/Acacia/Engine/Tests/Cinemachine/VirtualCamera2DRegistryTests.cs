using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras2D;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

public class VirtualCamera2DRegistryTests
{
    private static VirtualCamera2D MakeVCam(ulong entityBits, int priority)
    {
        // Priority is a woven blob-backed field, so a detached VCam needs the
        // test blob harness before it can be assigned.
        var entity = new Entity(entityBits);
        var vcam = DetachedScripts.Create<VirtualCamera2D>(entityBits);
        vcam.Entity = entity;
        vcam.Transform2D = Transform2D.For(entity);
        vcam.Priority = priority;
        return vcam;
    }

    [Fact]
    public void OnEnable_AddsToRegistry_OnDisable_Removes()
    {
        VirtualCamera2D.ClearRegistryForTests();
        try
        {
            var v1 = MakeVCam(0x0000000100000001UL, 10);
            var v2 = MakeVCam(0x0000000100000002UL, 20);

            Assert.Empty(VirtualCamera2D.All);

            ((IOnEnable)v1).OnEnable();
            ((IOnEnable)v2).OnEnable();
            Assert.Equal(2, VirtualCamera2D.All.Count);
            Assert.Contains(v1, VirtualCamera2D.All);
            Assert.Contains(v2, VirtualCamera2D.All);

            ((IOnEnable)v1).OnEnable();
            Assert.Equal(2, VirtualCamera2D.All.Count);

            ((IOnDisable)v1).OnDisable();
            Assert.Single(VirtualCamera2D.All);
            Assert.DoesNotContain(v1, VirtualCamera2D.All);

            ((IOnDisable)v2).OnDisable();
            Assert.Empty(VirtualCamera2D.All);
        }
        finally
        {
            VirtualCamera2D.ClearRegistryForTests();
        }
    }

    // Destroy-time registry leak (Fix 5): a VCam destroyed while still enabled must
    // deregister via OnDestroy, not leak a stale entry in All. OnDestroy is also
    // idempotent — calling it when already absent is a safe no-op.
    [Fact]
    public void OnDestroy_WhileEnabled_RemovesFromRegistry()
    {
        VirtualCamera2D.ClearRegistryForTests();
        try
        {
            var v = MakeVCam(0x0000000100000001UL, 10);

            ((IOnEnable)v).OnEnable();
            Assert.Contains(v, VirtualCamera2D.All);

            ((IOnDestroy)v).OnDestroy();
            Assert.DoesNotContain(v, VirtualCamera2D.All);
            Assert.Empty(VirtualCamera2D.All);

            var ex = Record.Exception(() => ((IOnDestroy)v).OnDestroy());
            Assert.Null(ex);
            Assert.Empty(VirtualCamera2D.All);
        }
        finally
        {
            VirtualCamera2D.ClearRegistryForTests();
        }
    }

    [Fact]
    public void EntityIndex_DerivesFromEntityBits_AndBreaksPriorityTie()
    {
        VirtualCamera2D.ClearRegistryForTests();
        try
        {
            var high = MakeVCam(5UL, 10);
            var low = MakeVCam(2UL, 10);
            ((IOnEnable)high).OnEnable();
            ((IOnEnable)low).OnEnable();

            var brain = DetachedScripts.Create<CameraBrain2D>();
            brain.DefaultBlendDuration = 0f;
            brain.ChannelMask = CameraChannel.Default;
            var candidates = new List<CameraCandidate2D>();
            foreach (var v in VirtualCamera2D.All)
            {
                candidates.Add(
                    new CameraCandidate2D(
                        v.Priority,
                        v.EntityIndex,
                        new CameraState2D
                        {
                            Position = new Vector2(v.EntityIndex, 0),
                            Rotation = 0f,
                            Zoom = 1f,
                            BackgroundColor = new Vector4(0f, 0f, 0f, 1f),
                        }
                    )
                );
            }

            CameraState2D output = brain.Resolve(candidates, 0.016f);

            Assert.Equal(low.EntityIndex, brain.ActiveVCam);
            Assert.Equal(low.EntityIndex, (ulong)output.Position.X);
        }
        finally
        {
            VirtualCamera2D.ClearRegistryForTests();
        }
    }
}
