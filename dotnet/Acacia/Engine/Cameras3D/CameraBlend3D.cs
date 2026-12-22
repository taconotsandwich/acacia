using Acacia.Engine.Cameras;
using Acacia.Engine.Curves;

namespace Acacia.Engine.Cameras3D;

/// <summary>
/// A pure, engine-free two-slot blend interpolator driving a single
/// <see cref="CameraState3D"/> output. It is in one of two phases:
/// <list type="bullet">
///   <item><b>Idle</b> — a single target state is passed through unchanged.</item>
///   <item><b>Blending</b> — the output interpolates from a captured
///   <c>from</c> state toward the current target over a fixed duration using an
///   <see cref="Ease"/> curve.</item>
/// </list>
/// The blend-continuity-at-interruption rule is enforced by
/// <see cref="SetTarget"/>: whenever the target changes mid-blend, the current
/// interpolated state is snapshotted as the new <c>from</c>, so the output never
/// pops. This type has no dependency on the ECS, the App, or any FFI and is
/// validated directly by unit tests.
/// </summary>
internal sealed class CameraBlend3D
{
    private readonly CameraBlendCore<CameraState3D> _core = new(
        CameraState3D.Default,
        CinemachineGuards.RequireCameraState3D,
        StatesEqual,
        CameraState3D.Lerp
    );

    internal CameraBlendCore<CameraState3D> Core => _core;

    /// <summary>The state the brain should currently apply to the real camera.</summary>
    public CameraState3D Output => _core.Output;

    /// <summary>True while an active blend is in progress (not yet complete).</summary>
    public bool IsBlending => _core.IsBlending;

    /// <summary>
    /// Normalized blend progress in [0, 1]. Returns 1 when idle (i.e. the output
    /// has fully settled on the target).
    /// </summary>
    public float Progress => _core.Progress;

    /// <summary>The state the machine is currently driving toward.</summary>
    public CameraState3D Target => _core.Target;

    /// <summary>
    /// Force the machine to a settled state with no active blend. Used to seed the
    /// very first frame so the first resolved VCam appears without a blend from a
    /// stale default.
    /// </summary>
    public void Snap(in CameraState3D state) => _core.Snap(in state);

    /// <summary>
    /// Set the desired target state.
    /// <para>
    /// If the machine has never been seeded, the target is snapped to immediately
    /// (first activation should not blend from an arbitrary default).
    /// </para>
    /// <para>
    /// Otherwise, if <paramref name="target"/> differs from the current target a new
    /// blend begins. The <c>from</c> state is the <i>current interpolated output</i>:
    /// when idle that is simply the previous target, and when already blending it is
    /// the live mid-blend value — which is precisely what guarantees continuity at an
    /// interruption.
    /// </para>
    /// A zero <paramref name="duration"/> resolves to an instant cut.
    /// </summary>
    public void SetTarget(in CameraState3D target, float duration, Ease ease) =>
        _core.SetTarget(in target, duration, ease);

    /// <summary>
    /// Update the destination of the <i>current</i> live VCam without restarting the
    /// blend. Used when the same VCam stays live but its pose moves frame-to-frame:
    /// an in-flight blend keeps its elapsed time and easing curve and simply tracks the
    /// VCam's latest pose, and once settled the output follows the pose exactly. Unlike
    /// <see cref="SetTarget"/> this never resets the timer or snapshots a new origin, so
    /// a continuously-moving live VCam settles instead of restarting every frame.
    /// </summary>
    public void Retarget(in CameraState3D target) => _core.Retarget(in target);

    /// <summary>
    /// Advance the active blend by <paramref name="dt"/> and recompute the output.
    /// A no-op (beyond returning the settled output) when idle.
    /// </summary>
    public CameraState3D Advance(float dt) => _core.Advance(dt);

    private static bool StatesEqual(in CameraState3D a, in CameraState3D b) =>
        a.Position == b.Position
        && a.Rotation == b.Rotation
        && a.FieldOfView == b.FieldOfView
        && a.NearClip == b.NearClip
        && a.FarClip == b.FarClip
        && a.Dutch == b.Dutch
        && a.Lens == b.Lens;
}
