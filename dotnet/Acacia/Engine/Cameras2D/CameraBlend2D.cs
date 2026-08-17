using Acacia.Engine.Cameras;
using Acacia.Engine.Tweening;

namespace Acacia.Engine.Cameras2D;

/// <summary>
/// A pure, engine-free two-slot blend interpolator driving a single
/// <see cref="CameraState2D"/> output.
/// </summary>
public sealed class CameraBlend2D
{
    private CameraState2D _from = CameraState2D.Default;
    private CameraState2D _target = CameraState2D.Default;
    private CameraState2D _output = CameraState2D.Default;

    private float _duration;
    private Ease _ease;
    private float _elapsed;
    private bool _blending;
    private bool _initialized;

    /// <summary>The state the brain should currently apply to the real 2D camera.</summary>
    public CameraState2D Output => _output;

    /// <summary>True while an active blend is in progress.</summary>
    public bool IsBlending => _blending;

    /// <summary>Normalized blend progress in [0, 1]. Returns 1 when idle.</summary>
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
    public CameraState2D Target => _target;

    /// <summary>Force the machine to a settled state with no active blend.</summary>
    public void Snap(in CameraState2D state)
    {
        CinemachineGuards.RequireCameraState2D(state, nameof(state));
        _from = state;
        _target = state;
        _output = state;
        _elapsed = 0f;
        _blending = false;
        _initialized = true;
    }

    /// <summary>
    /// Set the desired target state. Interrupting an active blend snapshots the
    /// current output as the new origin, preserving visual continuity.
    /// </summary>
    public void SetTarget(in CameraState2D target, float duration, Ease ease)
    {
        CinemachineGuards.RequireCameraState2D(target, nameof(target));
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
            _duration = duration;
            _ease = ease;
            return;
        }

        _from = _output;
        _target = target;
        _duration = duration;
        _ease = ease;
        _elapsed = 0f;
        _blending = true;

        if (_duration <= 0f)
        {
            _output = _target;
            _blending = false;
        }
    }

    /// <summary>
    /// Update the destination of the current live VCam without restarting the blend.
    /// Used when the same VCam stays live but its pose moves frame-to-frame so a
    /// continuously-moving live VCam settles instead of restarting every frame.
    /// </summary>
    public void Retarget(in CameraState2D target)
    {
        CinemachineGuards.RequireCameraState2D(target, nameof(target));

        if (!_initialized)
        {
            Snap(target);
            return;
        }

        _target = target;
        if (!_blending)
        {
            _from = target;
            _output = target;
        }
    }

    /// <summary>Advance the active blend by <paramref name="dt"/>.</summary>
    public CameraState2D Advance(float dt)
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
        _output = CameraState2D.Lerp(_from, _target, eased);

        if (t >= 1f)
        {
            _blending = false;
            _output = _target;
        }

        return _output;
    }

    private static bool StatesEqual(in CameraState2D a, in CameraState2D b)
    {
        return a.Position == b.Position
            && a.Rotation == b.Rotation
            && a.Zoom == b.Zoom
            && a.Background == b.Background;
    }
}
