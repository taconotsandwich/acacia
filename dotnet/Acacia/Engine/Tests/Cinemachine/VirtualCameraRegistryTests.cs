using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Cameras3D;
using Acacia.Engine.Rendering3D;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Exercises the <see cref="VirtualCamera3D"/> process-wide registry — the gather half
/// of the brain's late update — without a running App.
/// <para>
/// What is covered here: enable/disable membership in <see cref="VirtualCamera3D.All"/>,
/// the enabled-only filter, the entity-index tiebreak key, and feeding registry
/// membership into the brain's pure resolve core. What is NOT covered (because it is
/// pure <c>acacia_ffi</c> and that native library is absent in a bare
/// <c>dotnet test</c> process) is <see cref="VirtualCamera3D.Evaluate"/>'s world-pose
/// read and the final write to <see cref="Camera3D.Main"/>. Those require the headless
/// runtime harness discussed in the commit notes; here we supply explicit candidate
/// states instead of calling <see cref="VirtualCamera3D.Evaluate"/>.
/// </para>
/// </summary>
public class VirtualCameraRegistryTests
{
    private static VirtualCamera3D MakeVCam(ulong entityBits, int priority)
    {
        // Priority is a woven blob-backed field, so a detached VCam needs the
        // test blob harness before it can be assigned.
        var entity = new Entity(entityBits);
        var vcam = DetachedScripts.Create<VirtualCamera3D>(entityBits);
        vcam.Entity = entity;
        vcam.Transform3D = Transform3D.For(entity);
        vcam.Priority = priority;
        return vcam;
    }

    [Fact]
    public void OnEnable_AddsToRegistry_OnDisable_Removes()
    {
        VirtualCamera3D.ClearRegistryForTests();
        try
        {
            var v1 = MakeVCam(0x0000000100000001UL, 10);
            var v2 = MakeVCam(0x0000000100000002UL, 20);

            Assert.Empty(VirtualCamera3D.All);

            ((IOnEnable)v1).OnEnable();
            ((IOnEnable)v2).OnEnable();
            Assert.Equal(2, VirtualCamera3D.All.Count);
            Assert.Contains(v1, VirtualCamera3D.All);
            Assert.Contains(v2, VirtualCamera3D.All);

            // OnEnable is idempotent — re-enabling does not duplicate.
            ((IOnEnable)v1).OnEnable();
            Assert.Equal(2, VirtualCamera3D.All.Count);

            ((IOnDisable)v1).OnDisable();
            Assert.Single(VirtualCamera3D.All);
            Assert.DoesNotContain(v1, VirtualCamera3D.All);

            ((IOnDisable)v2).OnDisable();
            Assert.Empty(VirtualCamera3D.All);
        }
        finally
        {
            VirtualCamera3D.ClearRegistryForTests();
        }
    }

    // Destroy-time registry leak (Fix 5): a VCam destroyed while still enabled must
    // deregister via OnDestroy, not leak a stale entry in All. OnDestroy is also
    // idempotent with OnDisable — calling it when already absent is a safe no-op.
    [Fact]
    public void OnDestroy_WhileEnabled_RemovesFromRegistry()
    {
        VirtualCamera3D.ClearRegistryForTests();
        try
        {
            var v = MakeVCam(0x0000000100000001UL, 10);

            ((IOnEnable)v).OnEnable();
            Assert.Contains(v, VirtualCamera3D.All);

            // Destroyed while still enabled (no OnDisable first): must deregister.
            ((IOnDestroy)v).OnDestroy();
            Assert.DoesNotContain(v, VirtualCamera3D.All);
            Assert.Empty(VirtualCamera3D.All);

            // Idempotent: a second OnDestroy (or one after OnDisable already removed
            // it) must not throw.
            var ex = Record.Exception(() => ((IOnDestroy)v).OnDestroy());
            Assert.Null(ex);
            Assert.Empty(VirtualCamera3D.All);
        }
        finally
        {
            VirtualCamera3D.ClearRegistryForTests();
        }
    }

    [Fact]
    public void EntityIndex_DerivesFromEntityBits_AndBreaksPriorityTie()
    {
        VirtualCamera3D.ClearRegistryForTests();
        try
        {
            // Two VCams, equal priority, registered highest-index-first. Small bits so
            // the index round-trips exactly through the float Position.X check below.
            var high = MakeVCam(5UL, 10);
            var low = MakeVCam(2UL, 10);
            ((IOnEnable)high).OnEnable();
            ((IOnEnable)low).OnEnable();

            Assert.Equal(5UL, high.EntityIndex);
            Assert.Equal(2UL, low.EntityIndex);

            // Build candidates from registry membership (state supplied explicitly,
            // since Evaluate's transform read needs native that is absent in-test).
            var brain = DetachedScripts.Create<CameraBrain3D>();
            brain.DefaultBlendDuration = 0f;
            brain.ChannelMask = CameraChannel.Default;
            var candidates = new List<CameraCandidate3D>();
            foreach (var v in VirtualCamera3D.All)
            {
                candidates.Add(
                    new CameraCandidate3D(
                        v.Priority,
                        v.EntityIndex,
                        new CameraState3D
                        {
                            Position = new Vector3(v.EntityIndex, 0, 0),
                            Rotation = Quaternion.Identity,
                            FieldOfView = 60f,
                            NearClip = 0.1f,
                            FarClip = 1000f,
                        }
                    )
                );
            }

            CameraState3D output = brain.Resolve(candidates, 0.016f);

            // Lower entity index wins the tie.
            Assert.Equal(low.EntityIndex, brain.ActiveVCam);
            Assert.Equal(low.EntityIndex, (ulong)output.Position.X);
        }
        finally
        {
            VirtualCamera3D.ClearRegistryForTests();
        }
    }
}
