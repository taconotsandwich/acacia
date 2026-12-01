using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Tweening;

namespace Acacia.Engine.Cameras2D;

/// <summary>
/// Resolves enabled <see cref="VirtualCamera2D"/> instances and writes the blended
/// output to the Camera2D on this brain's entity.
/// </summary>
[Icon(EditorIcons.Camera)]
public sealed partial class CameraBrain2D : AcaciaScript2D, ILateUpdate
{
    /// <summary>A single 2D resolution input.</summary>
    public readonly struct Candidate
    {
        public Candidate(int priority, ulong entityIndex, CameraState2D state)
        {
            CinemachineGuards.RequireCandidateEntityIndex(entityIndex, nameof(entityIndex));
            CinemachineGuards.RequireCameraState2D(state, nameof(state));
            Priority = priority;
            EntityIndex = entityIndex;
            State = state;
        }

        /// <summary>Higher wins.</summary>
        public int Priority { get; }

        /// <summary>Lower wins on priority ties.</summary>
        public ulong EntityIndex { get; }

        /// <summary>The candidate VCam's evaluated camera state.</summary>
        public CameraState2D State { get; }
    }

    /// <summary>Default blend duration, in seconds.</summary>
    public float DefaultBlendDuration = 2f;

    /// <summary>Default easing curve applied to blends.</summary>
    public Ease DefaultBlendEase = Ease.InOutQuad;

    /// <summary>Channel(s) this brain listens to. Only vcams whose OutputChannel overlaps are considered. Default preserves single-brain behavior.</summary>
    public CameraChannel ChannelMask = CameraChannel.Default;

    private readonly CameraBlend2D _blend = new();
    private ulong _activeEntityIndex;
    private bool _hasActive;

    /// <summary>The entity index of the currently live VCam, or 0 when none is live.</summary>
    public ulong ActiveVCam => _hasActive ? _activeEntityIndex : 0UL;

    /// <summary>True while the brain is blending between two VCams.</summary>
    public bool IsBlending => _blend.IsBlending;

    /// <summary>Normalized blend progress in [0, 1]; 1 when settled.</summary>
    public float BlendProgress => _blend.Progress;

    /// <summary>The most recently resolved output state.</summary>
    public CameraState2D OutputState => _blend.Output;

    /// <summary>Resolve and blend the winning 2D candidate.</summary>
    public CameraState2D Resolve(IReadOnlyList<Candidate> candidates, float dt)
    {
        CinemachineGuards.RequireDeltaTime(dt, nameof(dt));
        ArgumentNullException.ThrowIfNull(candidates);

        if (candidates.Count == 0)
        {
            _hasActive = false;
            return _blend.Advance(dt);
        }

        CinemachineGuards.RequireBlendDuration(DefaultBlendDuration, nameof(DefaultBlendDuration));
        CinemachineGuards.RequireEase(DefaultBlendEase, nameof(DefaultBlendEase));
        CinemachineGuards.RequireCameraChannel(ChannelMask, nameof(ChannelMask));

        Candidate winner = candidates[0];
        ValidateCandidate(winner, 0);
        for (int i = 1; i < candidates.Count; i++)
        {
            Candidate c = candidates[i];
            ValidateCandidate(c, i);
            if (c.Priority > winner.Priority ||
                (c.Priority == winner.Priority && c.EntityIndex < winner.EntityIndex))
            {
                winner = c;
            }
        }

        // A blend should only begin when the LIVE VCam's IDENTITY changes. If the same
        // VCam stays live and merely moves, retarget the blend (continuation) so a
        // continuously-moving live VCam settles and tracks instead of restarting the
        // blend — and resetting its elapsed time — every frame.
        bool sameLiveVCam = _hasActive && winner.EntityIndex == _activeEntityIndex;

        _activeEntityIndex = winner.EntityIndex;
        _hasActive = true;

        if (sameLiveVCam)
            _blend.Retarget(winner.State);
        else
            _blend.SetTarget(winner.State, DefaultBlendDuration, DefaultBlendEase);

        return _blend.Advance(dt);
    }

    private static void ValidateCandidate(in Candidate candidate, int index)
    {
        string name = $"{nameof(candidate)}[{index}]";
        CinemachineGuards.RequireCandidateEntityIndex(candidate.EntityIndex, $"{name}.{nameof(Candidate.EntityIndex)}");
        CinemachineGuards.RequireCameraState2D(candidate.State, $"{name}.{nameof(Candidate.State)}");
    }

    /// <summary>Gather enabled 2D VCams, resolve, and write this entity's Camera2D.</summary>
    public void LateUpdate()
    {
        float dt = Time.DeltaTime;

        IReadOnlyList<VirtualCamera2D> vcams = VirtualCamera2D.All;
        if (vcams.Count == 0)
            return;

        var candidates = new List<Candidate>(vcams.Count);
        for (int i = 0; i < vcams.Count; i++)
        {
            VirtualCamera2D vcam = vcams[i];
            if (!vcam.Enabled)
                continue;
            if (!ChannelMatches(vcam.OutputChannel, ChannelMask))
                continue;
            candidates.Add(new Candidate(vcam.Priority, vcam.EntityIndex, vcam.Evaluate()));
        }

        if (candidates.Count == 0)
            return;

        CameraState2D output = Resolve(candidates, dt);
        WriteToCamera(output);
    }

    private void WriteToCamera(in CameraState2D state)
    {
        if (TryGet<Camera2D>(out var camera) && camera is not null)
        {
            Transform2D.SetWorldPose(new NodePose2D(state.Position, state.Rotation, Vector2.One));
            camera.Zoom = state.Zoom;
            camera.Background = state.Background;
        }
    }

    /// <summary>
    /// Returns true when <paramref name="output"/> and <paramref name="mask"/> share at
    /// least one bit — i.e. the vcam's channel is listened to by this brain. Pure and
    /// allocation-free so it is unit-testable without a running world.
    /// </summary>
    internal static bool ChannelMatches(CameraChannel output, CameraChannel mask)
    {
        CinemachineGuards.RequireCameraChannel(output, nameof(output));
        CinemachineGuards.RequireCameraChannel(mask, nameof(mask));
        return (output & mask) != 0;
    }
}
