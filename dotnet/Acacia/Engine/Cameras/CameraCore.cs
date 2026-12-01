using Acacia.Engine.Tweening;

namespace Acacia.Engine.Cameras;

internal delegate void CameraStateGuard<TState>(in TState state, string name);
internal delegate bool CameraStateEquals<TState>(in TState a, in TState b);
internal delegate TState CameraStateLerp<TState>(in TState from, in TState to, float t);
internal delegate TState CameraCandidateState<TCandidate, TState>(
    in TCandidate candidate,
    int index,
    out int priority,
    out ulong entityIndex);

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
        CameraStateLerp<TState> lerp)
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
        float eased = EaseEvaluator.Evaluate(_ease, t);
        _output = _lerp(in _from, in _target, eased);

        if (t >= 1f)
        {
            _blending = false;
            _output = _target;
        }

        return _output;
    }
}

/// <summary>
/// Thread-safe process-wide registry for enabled virtual cameras.
/// </summary>
internal sealed class VirtualCameraRegistry<TCam>
    where TCam : class
{
    private readonly List<TCam> _all = new();
    private readonly object _lock = new();

    internal IReadOnlyList<TCam> All => _all;

    internal void Register(TCam camera)
    {
        lock (_lock)
        {
            if (!_all.Contains(camera))
                _all.Add(camera);
        }
    }

    internal void Deregister(TCam camera)
    {
        lock (_lock)
        {
            _all.Remove(camera);
        }
    }

    internal void Reset()
    {
        lock (_lock)
        {
            _all.Clear();
        }
    }
}

/// <summary>
/// Shared candidate resolution, channel matching, and exponential damping helpers.
/// </summary>
internal static class CameraBrainCore
{
    internal static bool TryDampingAlpha(float deltaTime, float damping, out float alpha)
    {
        RuntimeReferenceGuards.RequireFinite(deltaTime, nameof(deltaTime));
        RuntimeReferenceGuards.RequireFinite(damping, nameof(damping));
        if (deltaTime < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(deltaTime), deltaTime, "Delta time must be non-negative.");
        if (damping < 0.0f)
            throw new ArgumentOutOfRangeException(nameof(damping), damping, "Damping must be non-negative.");

        if (damping == 0.0f)
        {
            alpha = 1.0f;
            return false;
        }

        alpha = 1.0f - MathF.Exp(-damping * deltaTime);
        return true;
    }

    internal static bool ChannelMatches(CameraChannel output, CameraChannel mask)
    {
        CinemachineGuards.RequireCameraChannel(output, nameof(output));
        CinemachineGuards.RequireCameraChannel(mask, nameof(mask));
        return (output & mask) != 0;
    }
}

internal sealed class CameraBrainResolver<TCandidate, TState>
{
    private readonly CameraBlendCore<TState> _blend;
    private readonly CameraCandidateState<TCandidate, TState> _readCandidate;
    private readonly Func<(float Duration, Ease Ease, CameraChannel ChannelMask)> _readSettings;
    private ulong _activeEntityIndex;
    private bool _hasActive;

    internal CameraBrainResolver(
        CameraBlendCore<TState> blend,
        CameraCandidateState<TCandidate, TState> readCandidate,
        Func<(float Duration, Ease Ease, CameraChannel ChannelMask)> readSettings)
    {
        _blend = blend;
        _readCandidate = readCandidate;
        _readSettings = readSettings;
    }

    internal ulong ActiveVCam => _hasActive ? _activeEntityIndex : 0UL;

    internal bool IsBlending => _blend.IsBlending;

    internal float BlendProgress => _blend.Progress;

    internal TState OutputState => _blend.Output;

    internal TState Resolve(IReadOnlyList<TCandidate> candidates, float dt)
    {
        CinemachineGuards.RequireDeltaTime(dt, nameof(dt));
        ArgumentNullException.ThrowIfNull(candidates);

        if (candidates.Count == 0)
        {
            _hasActive = false;
            return _blend.Advance(dt);
        }

        (float defaultBlendDuration, Ease defaultBlendEase, CameraChannel channelMask) = _readSettings();
        CinemachineGuards.RequireBlendDuration(defaultBlendDuration, "DefaultBlendDuration");
        CinemachineGuards.RequireEase(defaultBlendEase, "DefaultBlendEase");
        CinemachineGuards.RequireCameraChannel(channelMask, "ChannelMask");

        TCandidate first = candidates[0];
        TState winnerState = _readCandidate(in first, 0, out int winnerPriority, out ulong winnerEntityIndex);
        for (int i = 1; i < candidates.Count; i++)
        {
            TCandidate c = candidates[i];
            TState state = _readCandidate(in c, i, out int priority, out ulong entityIndex);
            if (priority > winnerPriority || (priority == winnerPriority && entityIndex < winnerEntityIndex))
            {
                winnerPriority = priority;
                winnerEntityIndex = entityIndex;
                winnerState = state;
            }
        }

        bool sameLiveVCam = _hasActive && winnerEntityIndex == _activeEntityIndex;
        _activeEntityIndex = winnerEntityIndex;
        _hasActive = true;

        if (sameLiveVCam)
            _blend.Retarget(in winnerState);
        else
            _blend.SetTarget(in winnerState, defaultBlendDuration, defaultBlendEase);

        return _blend.Advance(dt);
    }
}
