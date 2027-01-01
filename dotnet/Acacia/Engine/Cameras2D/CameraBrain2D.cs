using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Curves;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering2D;

namespace Acacia.Engine.Cameras2D;

/// <summary>
/// Resolves enabled <see cref="VirtualCamera2D"/> instances and writes the blended
/// output to the Camera2D on this brain's entity. It runs in LateUpdate at execution order 1200, after
/// <see cref="CameraFollow2D"/> and <see cref="CameraConfiner2D"/>.
/// </summary>
[Icon(EditorIcons.Camera)]
[ExecutionOrder(CameraExecutionOrder.Brain)]
public sealed partial class CameraBrain2D : AcaciaScript2D, ILateUpdate
{
    /// <summary>Default blend duration, in seconds.</summary>
    public float DefaultBlendDuration = 2f;

    [SerializeField, HideInInspector]
    private uint _defaultBlendEaseTag = Ease.TagInOutQuad;

    [SerializeField, HideInInspector]
    private uint _defaultBlendEaseA;

    [SerializeField, HideInInspector]
    private uint _defaultBlendEaseB;

    [SerializeField, HideInInspector]
    private uint _defaultBlendEaseC;

    [SerializeField, HideInInspector]
    private uint _defaultBlendEaseD;

    /// <summary>Default easing curve applied to blends.</summary>
    public Ease DefaultBlendEase
    {
        get =>
            new(
                new FfiEase
                {
                    Tag = _defaultBlendEaseTag,
                    A = _defaultBlendEaseA,
                    B = _defaultBlendEaseB,
                    C = _defaultBlendEaseC,
                    D = _defaultBlendEaseD,
                }
            );
        set
        {
            FfiEase wire = value.Wire;
            _defaultBlendEaseTag = wire.Tag;
            _defaultBlendEaseA = wire.A;
            _defaultBlendEaseB = wire.B;
            _defaultBlendEaseC = wire.C;
            _defaultBlendEaseD = wire.D;
        }
    }

    /// <summary>
    /// Channel(s) this brain listens to. Only vcams whose OutputChannel overlaps are considered. Default preserves
    /// single-brain behavior.
    /// </summary>
    public CameraChannel ChannelMask = CameraChannel.Default;

    private readonly CameraBrainResolver<CameraCandidate2D, CameraState2D> _resolver;

    public CameraBrain2D()
    {
        _resolver = new(new CameraBlend2D().Core, ReadAndValidateCandidate, () =>
            (DefaultBlendDuration, DefaultBlendEase, ChannelMask)
        );
    }

    /// <summary>The entity of the live virtual camera, or the default entity when none is live.</summary>
    public Entity ActiveCamera => _resolver.ActiveCamera;

    /// <summary>True while the brain is blending between two VCams.</summary>
    public bool IsBlending => _resolver.IsBlending;

    /// <summary>Normalized blend progress in [0, 1]; 1 when settled.</summary>
    public float BlendProgress => _resolver.BlendProgress;

    /// <summary>The most recently resolved output state.</summary>
    public CameraState2D OutputState => _resolver.OutputState;

    /// <summary>Resolve and blend the winning 2D candidate.</summary>
    internal CameraState2D Resolve(IReadOnlyList<CameraCandidate2D> candidates, float dt) =>
        _resolver.Resolve(candidates, dt);

    private static CameraState2D ReadAndValidateCandidate(
        in CameraCandidate2D candidate,
        int index,
        out int priority,
        out Entity camera
    )
    {
        string name = $"{nameof(candidate)}[{index}]";
        CinemachineGuards.RequireCandidateCamera(candidate.Camera, $"{name}.{nameof(CameraCandidate2D.Camera)}");
        CinemachineGuards.RequireCameraState2D(candidate.State, $"{name}.{nameof(CameraCandidate2D.State)}");
        priority = candidate.Priority;
        camera = candidate.Camera;
        return candidate.State;
    }

    /// <summary>Gather enabled 2D VCams, resolve, and write this entity's Camera2D.</summary>
    void ILateUpdate.LateUpdate()
    {
        float dt = Time.DeltaTime;

        IReadOnlyList<VirtualCamera2D> vcams = VirtualCamera2D.All;
        if (vcams.Count == 0)
            return;

        var candidates = new List<CameraCandidate2D>(vcams.Count);
        for (int i = 0; i < vcams.Count; i++)
        {
            VirtualCamera2D vcam = vcams[i];
            if (!vcam.Enabled)
                continue;
            if (!ChannelMatches(vcam.OutputChannel, ChannelMask))
                continue;
            candidates.Add(new CameraCandidate2D(vcam.Priority, vcam.Entity, vcam.Evaluate()));
        }

        if (candidates.Count == 0)
            return;

        CameraState2D output = Resolve(candidates, dt);
        WriteToCamera(output);
    }

    internal void WriteToCamera(in CameraState2D state)
    {
        if (TryGet<Camera2D>(out var camera) && camera is not null)
        {
            Transform2D.SetWorldPose(new NodePose2D(state.Position, state.Rotation, Vector2.One));
            camera.Zoom = state.Zoom;
            camera.ClearColor = state.ClearColor;
        }
    }

    /// <summary>
    /// Returns true when <paramref name="output"/> and <paramref name="mask"/> share at
    /// least one bit — i.e. the vcam's channel is listened to by this brain. Pure and
    /// allocation-free so it is unit-testable without a running world.
    /// </summary>
    internal static bool ChannelMatches(CameraChannel output, CameraChannel mask) =>
        CameraBrainCore.ChannelMatches(output, mask);
}
