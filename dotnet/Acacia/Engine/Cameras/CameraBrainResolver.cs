using Acacia.Engine.Curves;

namespace Acacia.Engine.Cameras;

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
        Func<(float Duration, Ease Ease, CameraChannel ChannelMask)> readSettings
    )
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
