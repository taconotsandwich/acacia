using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Cinemachine;
using Xunit;

namespace Acacia.Engine.Tests.Cinemachine;

/// <summary>
/// Exercises the <see cref="VirtualCamera"/> process-wide registry — the gather half
/// of <see cref="CameraBrain.LateUpdate"/> — without a running App.
/// <para>
/// What is covered here: enable/disable membership in <see cref="VirtualCamera.All"/>,
/// the enabled-only filter, the entity-index tiebreak key, and feeding registry
/// membership into the brain's pure resolve core. What is NOT covered (because it is
/// pure <c>acacia_ffi</c> and that native library is absent in a bare
/// <c>dotnet test</c> process) is <see cref="VirtualCamera.Evaluate"/>'s world-pose
/// read and the final write to <see cref="Camera.Main"/>. Those require the headless
/// runtime harness discussed in the commit notes; here we supply explicit candidate
/// states instead of calling <see cref="VirtualCamera.Evaluate"/>.
/// </para>
/// </summary>
public class VirtualCameraRegistryTests
{
    private static VirtualCamera MakeVCam(ulong entityBits, int priority)
    {
        var entity = new Entity { Bits = entityBits };
        return new VirtualCamera
        {
            Entity = new EntityRef(entity),
            Transform3D = Transform3D.For(entity),
            Priority = priority,
        };
    }

    [Fact]
    public void OnEnable_AddsToRegistry_OnDisable_Removes()
    {
        VirtualCamera.ClearRegistryForTests();
        try
        {
            var v1 = MakeVCam(0x0000000100000001UL, 10);
            var v2 = MakeVCam(0x0000000100000002UL, 20);

            Assert.Empty(VirtualCamera.All);

            v1.OnEnable();
            v2.OnEnable();
            Assert.Equal(2, VirtualCamera.All.Count);
            Assert.Contains(v1, VirtualCamera.All);
            Assert.Contains(v2, VirtualCamera.All);

            // OnEnable is idempotent — re-enabling does not duplicate.
            v1.OnEnable();
            Assert.Equal(2, VirtualCamera.All.Count);

            v1.OnDisable();
            Assert.Single(VirtualCamera.All);
            Assert.DoesNotContain(v1, VirtualCamera.All);

            v2.OnDisable();
            Assert.Empty(VirtualCamera.All);
        }
        finally
        {
            VirtualCamera.ClearRegistryForTests();
        }
    }

    // Destroy-time registry leak (Fix 5): a VCam destroyed while still enabled must
    // deregister via OnDestroy, not leak a stale entry in All. OnDestroy is also
    // idempotent with OnDisable — calling it when already absent is a safe no-op.
    [Fact]
    public void OnDestroy_WhileEnabled_RemovesFromRegistry()
    {
        VirtualCamera.ClearRegistryForTests();
        try
        {
            var v = MakeVCam(0x0000000100000001UL, 10);

            v.OnEnable();
            Assert.Contains(v, VirtualCamera.All);

            // Destroyed while still enabled (no OnDisable first): must deregister.
            v.OnDestroy();
            Assert.DoesNotContain(v, VirtualCamera.All);
            Assert.Empty(VirtualCamera.All);

            // Idempotent: a second OnDestroy (or one after OnDisable already removed
            // it) must not throw.
            var ex = Record.Exception(() => v.OnDestroy());
            Assert.Null(ex);
            Assert.Empty(VirtualCamera.All);
        }
        finally
        {
            VirtualCamera.ClearRegistryForTests();
        }
    }

    [Fact]
    public void EntityIndex_DerivesFromEntityBits_AndBreaksPriorityTie()
    {
        VirtualCamera.ClearRegistryForTests();
        try
        {
            // Two VCams, equal priority, registered highest-index-first. Small bits so
            // the index round-trips exactly through the float Position.X check below.
            var high = MakeVCam(5UL, 10);
            var low = MakeVCam(2UL, 10);
            high.OnEnable();
            low.OnEnable();

            Assert.Equal(5UL, high.EntityIndex);
            Assert.Equal(2UL, low.EntityIndex);

            // Build candidates from registry membership (state supplied explicitly,
            // since Evaluate's transform read needs native that is absent in-test).
            var brain = new CameraBrain { DefaultBlendDuration = 0f };
            var candidates = new List<CameraBrain.Candidate>();
            foreach (var v in VirtualCamera.All)
            {
                candidates.Add(new CameraBrain.Candidate(
                    v.Priority,
                    v.EntityIndex,
                    new CameraState
                    {
                        Position = new Vector3(v.EntityIndex, 0, 0),
                        Rotation = Quaternion.Identity,
                        FieldOfView = 60f,
                        NearClip = 0.1f,
                        FarClip = 1000f,
                    }));
            }

            CameraState output = brain.Resolve(candidates, 0.016f);

            // Lower entity index wins the tie.
            Assert.Equal(low.EntityIndex, brain.ActiveVCam);
            Assert.Equal(low.EntityIndex, (ulong)output.Position.X);
        }
        finally
        {
            VirtualCamera.ClearRegistryForTests();
        }
    }
}
