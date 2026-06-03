using System.Collections.Generic;
using System.Numerics;

namespace Acacia.Engine.Cinemachine;

/// <summary>
/// A lightweight camera that declares intent ("be here, look this way, with this
/// lens") without owning any camera hardware. A single <see cref="CameraBrain"/>
/// on the real camera entity resolves which <see cref="VirtualCamera3D"/> is live and
/// blends between them.
/// <para>
/// For Commit 2 the evaluation is a straight passthrough: the world pose comes from
/// this entity's <see cref="Component3D.Transform3D"/> and the lens from the inspector
/// fields. The Body/Aim/Noise pipeline arrives in later commits.
/// </para>
/// <para>
/// Enabled instances register themselves in a process-wide list via
/// <see cref="IOnEnable"/>/<see cref="IOnDisable"/> so the brain can enumerate
/// candidates without scanning the world. <see cref="IOnDestroy"/> also deregisters,
/// so a VCam destroyed while still enabled does not leak a stale entry in
/// <see cref="All"/>.
/// </para>
/// </summary>
public sealed partial class VirtualCamera3D : AcaciaScript3D, IOnEnable, IOnDisable, IOnDestroy
{
    private static readonly List<VirtualCamera3D> s_all = new();
    private static readonly object s_lock = new();

    // -- Identity --

    /// <summary>Higher priority wins. Ties broken by lowest entity index.</summary>
    public int Priority;

    /// <summary>Channel(s) this vcam broadcasts on. A brain considers it when its ChannelMask overlaps.</summary>
    public CameraChannel OutputChannel = CameraChannel.Default;

    // -- Lens --

    /// <summary>Vertical field of view, in degrees.</summary>
    public float FieldOfView = 60f;

    /// <summary>Near clip plane distance.</summary>
    public float NearClip = 0.1f;

    /// <summary>Far clip plane distance.</summary>
    public float FarClip = 1000f;

    /// <summary>Roll angle ("Dutch tilt"), in degrees.</summary>
    public float Dutch = 0f;

    /// <summary>
    /// All currently enabled virtual cameras, in registration order. The brain reads
    /// this each frame to gather blend candidates. Exposed read-only; membership is
    /// managed by the lifecycle callbacks.
    /// </summary>
    public static IReadOnlyList<VirtualCamera3D> All => s_all;

    /// <summary>
    /// A stable per-entity sort key used to break priority ties (lower wins,
    /// "created earlier"). Derived from the raw entity bits, matching the spec's
    /// "lower entity index" rule.
    /// </summary>
    public ulong EntityIndex => Entity.Inner.Bits;

    /// <inheritdoc/>
    public void OnEnable()
    {
        lock (s_lock)
        {
            if (!s_all.Contains(this))
                s_all.Add(this);
        }
    }

    /// <inheritdoc/>
    public void OnDisable()
    {
        Deregister();
    }

    /// <inheritdoc/>
    public void OnDestroy()
    {
        // A VCam can be destroyed while still enabled (OnDisable is not guaranteed to
        // run first), so deregister here too to avoid leaking a stale entry in All.
        Deregister();
    }

    /// <summary>
    /// Remove this VCam from the process-wide registry. Idempotent: removing when
    /// already absent is safe and a no-op.
    /// </summary>
    private void Deregister()
    {
        lock (s_lock)
        {
            s_all.Remove(this);
        }
    }

    /// <summary>
    /// Compute this VCam's camera state. For Commit 2 this is a passthrough of the
    /// entity's world pose and the configured lens. The Body/Aim/Noise pipeline
    /// arrives in later commits.
    /// </summary>
    public CameraState Evaluate()
    {
        Vector3 position = Vector3.Zero;
        Quaternion rotation = Quaternion.Identity;

        if (Transform3D is not null)
        {
            position = Transform3D.WorldPosition;
            rotation = Transform3D.WorldRotation;
        }

        return new CameraState
        {
            Position = position,
            Rotation = rotation,
            FieldOfView = FieldOfView,
            NearClip = NearClip,
            FarClip = FarClip,
            Dutch = Dutch,
        };
    }

    /// <summary>
    /// Test-only hook to clear the process-wide registry between unit tests, since the
    /// registry is static and persists across test cases in the same process.
    /// </summary>
    internal static void ClearRegistryForTests()
    {
        lock (s_lock)
        {
            s_all.Clear();
        }
    }
}
