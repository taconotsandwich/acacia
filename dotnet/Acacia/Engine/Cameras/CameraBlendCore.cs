using Acacia.Engine.Curves;

namespace Acacia.Engine.Cameras;

/// <summary>
/// Two-slot continuous-at-interruption blend state machine shared by 2D and 3D camera blends.
/// </summary>
internal sealed class CameraBlendCore<TState>
{
    private readonly CameraStateGuard<TState> _requireState;
    private readonly CameraStateEquals<TState> _statesEqual;
    private readonly CameraStateLerp<TState> _lerp;

    private TState _from;
    private TState _target;
    private TState _output;
    private float _duration;
    private Ease _ease;
    private float _elapsed;
    private bool _blending;
    private bool _initialized;

    internal CameraBlendCore(
        TState initial,
        CameraStateGuard<TState> requireState,
        CameraStateEquals<TState> statesEqual,
        CameraStateLerp<TState> lerp
    )
    {
        _from = initial;
        _target = initial;
        _output = initial;
        _requireState = requireState;
        _statesEqual = statesEqual;
        _lerp = lerp;
    }

    internal TState Output => _output;

    internal bool IsBlending => _blending;

    internal float Progress => !_blending || _duration <= 0f ? 1f : Math.Clamp(_elapsed / _duration, 0f, 1f);

    internal TState Target => _target;

    internal void Snap(in TState state)
    {
        _requireState(in state, nameof(state));
        _from = state;
        _target = state;
        _output = state;
        _elapsed = 0f;
        _blending = false;
        _initialized = true;
    }

    internal void SetTarget(in TState target, float duration, Ease ease)
    {
        _requireState(in target, nameof(target));
        CinemachineGuards.RequireBlendDuration(duration, nameof(duration));
        CinemachineGuards.RequireEase(ease, nameof(ease));

        if (!_initialized)
        {
            _duration = duration;
            _ease = ease;
            Snap(in target);
            return;
        }

        if (_statesEqual(in target, in _target))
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

    internal void Retarget(in TState target)
    {
        _requireState(in target, nameof(target));

        if (!_initialized)
        {
            Snap(in target);
            return;
        }

        _target = target;
        if (!_blending)
        {
            _from = target;
            _output = target;
        }
    }

    internal TState Advance(float dt)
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
        float eased = _ease.Evaluate(t);
        _output = _lerp(in _from, in _target, eased);

        if (t >= 1f)
        {
            _blending = false;
            _output = _target;
        }

        return _output;
    }
}
