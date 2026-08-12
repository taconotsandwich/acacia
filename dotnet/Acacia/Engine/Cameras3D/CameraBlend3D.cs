using Acacia.Engine.Cameras;
using Acacia.Engine.Tweening;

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
/// The blend-continuity-at-interruption rule (spec 8d §7) is enforced by
/// <see cref="SetTarget"/>: whenever the target changes mid-blend, the current
/// interpolated state is snapshotted as the new <c>from</c>, so the output never
/// pops. This type has no dependency on the ECS, the App, or any FFI and is
/// validated directly by unit tests.
/// </summary>
public sealed class CameraBlend3D
{
    private CameraState3D _from = CameraState3D.Default;
    private CameraState3D _target = CameraState3D.Default;
    private CameraState3D _output = CameraState3D.Default;

    private float _duration;
    private Ease _ease;
    private float _elapsed;
    private bool _blending;
    private bool _initialized;

    /// <summary>The state the brain should currently apply to the real camera.</summary>
    public CameraState3D Output => _output;

    /// <summary>True while an active blend is in progress (not yet complete).</summary>
    public bool IsBlending => _blending;

    /// <summary>
    /// Normalized blend progress in [0, 1]. Returns 1 when idle (i.e. the output
    /// has fully settled on the target).
    /// </summary>
    public float Progress
    {
        get
        {
            if (!_blending)
                return 1f;
            if (_duration <= 0f)
                return 1f;
            return Math.Clamp(_elapsed / _duration, 0f, 1f);
        }
    }

    /// <summary>The state the machine is currently driving toward.</summary>
    public CameraState3D Target => _target;

    /// <summary>
    /// Force the machine to a settled state with no active blend. Used to seed the
    /// very first frame so the first resolved VCam appears without a blend from a
    /// stale default.
    /// </summary>
    public void Snap(in CameraState3D state)
    {
        CinemachineGuards.RequireCameraState3D(state, nameof(state));
        _from = state;
        _target = state;
        _output = state;
        _elapsed = 0f;
        _blending = false;
        _initialized = true;
    }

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
    public void SetTarget(in CameraState3D target, float duration, Ease ease)
    {
        CinemachineGuards.RequireCameraState3D(target, nameof(target));
        CinemachineGuards.RequireBlendDuration(duration, nameof(duration));
        CinemachineGuards.RequireEase(ease, nameof(ease));

        if (!_initialized)
        {
            _duration = duration;
            _ease = ease;
            Snap(target);
            return;
        }

        if (StatesEqual(target, _target))
        {
            // Same destination: keep the in-flight blend (if any) running so the
            // easing curve is not disturbed. Only refresh the curve parameters.
            _duration = duration;
            _ease = ease;
            return;
        }

        // New destination mid-flight: snapshot the live output as the new origin so
        // the transition is C0-continuous (no pop), then restart the blend timer.
        _from = _output;
        _target = target;
        _duration = duration;
        _ease = ease;
        _elapsed = 0f;
        _blending = true;

        if (_duration <= 0f)
        {
            // Instant cut: settle immediately.
            _output = _target;
            _blending = false;
        }
    }

    /// <summary>
    /// Update the destination of the <i>current</i> live VCam without restarting the
    /// blend. Used when the same VCam stays live but its pose moves frame-to-frame:
    /// an in-flight blend keeps its elapsed time and easing curve and simply tracks the
    /// VCam's latest pose, and once settled the output follows the pose exactly. Unlike
    /// <see cref="SetTarget"/> this never resets the timer or snapshots a new origin, so
    /// a continuously-moving live VCam settles instead of restarting every frame.
    /// </summary>
    public void Retarget(in CameraState3D target)
    {
        CinemachineGuards.RequireCameraState3D(target, nameof(target));

        if (!_initialized)
        {
            Snap(target);
            return;
        }

        _target = target;
        if (!_blending)
        {
            // Settled on this VCam: follow its pose directly.
            _from = target;
            _output = target;
        }
    }

    /// <summary>
    /// Advance the active blend by <paramref name="dt"/> and recompute the output.
    /// A no-op (beyond returning the settled output) when idle.
    /// </summary>
    public CameraState3D Advance(float dt)
    {
        CinemachineGuards.RequireDeltaTime(dt, nameof(dt));

        if (!_initialized)
            return _output;

        if (!_blending)
        {
            _output = _target;
            return _output;
        }

        if (_duration <= 0f)
        {
            _output = _target;
            _blending = false;
            return _output;
        }

        _elapsed += dt;
        float t = Math.Clamp(_elapsed / _duration, 0f, 1f);
        float eased = EaseEvaluator.Evaluate(_ease, t);
        _output = CameraState3D.Lerp(_from, _target, eased);

        if (t >= 1f)
        {
            _blending = false;
            _output = _target;
        }

        return _output;
    }

    private static bool StatesEqual(in CameraState3D a, in CameraState3D b)
    {
        return a.Position == b.Position
            && a.Rotation == b.Rotation
            && a.FieldOfView == b.FieldOfView
            && a.NearClip == b.NearClip
            && a.FarClip == b.FarClip
            && a.Dutch == b.Dutch;
    }
}
