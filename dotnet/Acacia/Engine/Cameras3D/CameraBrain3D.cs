using System.Collections.Generic;
using System.Numerics;
using Acacia.Engine.Cameras;
using Acacia.Engine.Tweening;

namespace Acacia.Engine.Cameras3D;

/// <summary>
/// The single resolver that lives on the real camera entity. Each
/// <see cref="ILateUpdate"/> tick it gathers the enabled virtual cameras, picks the
/// highest-priority one (tie broken by lowest entity index), drives a
/// <see cref="CameraBlend3D"/> toward that VCam's state, and writes the result to its
/// <see cref="TargetCamera"/> (the engine main camera by default).
/// <para>
/// The resolve-and-blend logic is factored into the pure, App-free
/// <see cref="Resolve(IReadOnlyList{Candidate}, float)"/> so it can be unit tested
/// without a running world. The lifecycle method is only the thin glue that gathers
/// candidates and writes the camera; it is exercised by the registration test and the
/// standard write APIs rather than by the logic tests.
/// </para>
/// </summary>
public sealed partial class CameraBrain3D : AcaciaScript3D, ILateUpdate
{
    /// <summary>
    /// A single resolution input: the priority, the tiebreak key, and the VCam's
    /// already-evaluated <see cref="CameraState3D"/>. Plain data so the core needs no
    /// engine types.
    /// </summary>
    public readonly struct Candidate
    {
        public Candidate(int priority, ulong entityIndex, CameraState3D state)
        {
            CinemachineGuards.RequireCandidateEntityIndex(entityIndex, nameof(entityIndex));
            CinemachineGuards.RequireCameraState3D(state, nameof(state));
            Priority = priority;
            EntityIndex = entityIndex;
            State = state;
        }

        /// <summary>Higher wins.</summary>
        public int Priority { get; }

        /// <summary>Lower wins on a priority tie ("created earlier").</summary>
        public ulong EntityIndex { get; }

        /// <summary>The candidate VCam's evaluated camera state.</summary>
        public CameraState3D State { get; }
    }

    /// <summary>Default blend duration, in seconds, when transitioning between VCams.</summary>
    public float DefaultBlendDuration = 2f;

    /// <summary>Default easing curve applied to blends.</summary>
    public Ease DefaultBlendEase = Ease.InOutQuad;

    /// <summary>Channel(s) this brain listens to. Only vcams whose OutputChannel overlaps are considered. Default preserves single-brain behavior.</summary>
    public CameraChannel ChannelMask = CameraChannel.Default;

    /// <summary>
    /// The camera this brain drives. When null (the default) the brain drives the
    /// engine's main camera (<see cref="Camera3D.Main"/> -- the highest-priority enabled
    /// base camera). Set this to drive a specific camera instead, e.g. a split-screen
    /// viewport camera or a render-to-texture camera, so a world can run more than one
    /// brain at once.
    /// </summary>
    public Camera3D? TargetCamera;

    private readonly CameraBlend3D _blend = new();
    private ulong _activeEntityIndex;
    private bool _hasActive;

    /// <summary>The entity index of the currently live VCam, or 0 when none is live.</summary>
    public ulong ActiveVCam => _hasActive ? _activeEntityIndex : 0UL;

    /// <summary>True while the brain is blending between two VCams.</summary>
    public bool IsBlending => _blend.IsBlending;

    /// <summary>Normalized blend progress in [0, 1]; 1 when settled.</summary>
    public float BlendProgress => _blend.Progress;

    /// <summary>The most recently resolved output state.</summary>
    public CameraState3D OutputState => _blend.Output;

    /// <summary>
    /// Pure resolution core. Selects the winning candidate (highest priority, then
    /// lowest entity index), updates the internal blend toward it, advances by
    /// <paramref name="dt"/>, and returns the output state.
    /// <para>
    /// With zero candidates the brain holds its last output (or
    /// <see cref="CameraState3D.Default"/> if it has never resolved one) and never
    /// throws — this is the documented no-VCams no-op.
    /// </para>
    /// </summary>
    public CameraState3D Resolve(IReadOnlyList<Candidate> candidates, float dt)
    {
        CinemachineGuards.RequireDeltaTime(dt, nameof(dt));
        ArgumentNullException.ThrowIfNull(candidates);

        if (candidates.Count == 0)
        {
            _hasActive = false;
            // Hold the current output; advancing keeps any in-flight blend coherent
            // but, with no new target, simply settles on the last target.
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
        CinemachineGuards.RequireCameraState3D(candidate.State, $"{name}.{nameof(Candidate.State)}");
    }

    /// <summary>
    /// Engine glue: gather enabled VCams, resolve, and write the result to
    /// <see cref="TargetCamera"/> (the main camera by default). Safely no-ops when the
    /// target camera is absent or there are no virtual cameras.
    /// </summary>
    public void LateUpdate()
    {
        float dt = Time.DeltaTime;

        IReadOnlyList<VirtualCamera3D> vcams = VirtualCamera3D.All;
        if (vcams.Count == 0)
            return;

        var candidates = new List<Candidate>(vcams.Count);
        for (int i = 0; i < vcams.Count; i++)
        {
            VirtualCamera3D vcam = vcams[i];
            if (!vcam.Enabled)
                continue;
            if (!ChannelMatches(vcam.OutputChannel, ChannelMask))
                continue;
            candidates.Add(new Candidate(vcam.Priority, vcam.EntityIndex, vcam.Evaluate()));
        }

        if (candidates.Count == 0)
            return;

        CameraState3D output = Resolve(candidates, dt);

        // Drive the explicit target camera when set, otherwise the engine main camera.
        EntityRef cameraEntity = TargetCamera?.Entity ?? Camera3D.Main;
        if (!cameraEntity.IsAlive)
            return;

        WriteToCamera(cameraEntity, output);
    }

    private static void WriteToCamera(EntityRef cameraEntity, in CameraState3D state)
    {
        if (cameraEntity.Node?.TryGet<Camera3D>(out var camera) == true && camera is not null)
        {
            // Fold the Dutch (roll) into the orientation about the camera's local
            // forward axis before writing the pose; the resolved rotation alone does
            // not carry it.
            var rot = ApplyDutch(state.Rotation, state.Dutch);
            camera.Transform3D.SetWorldPose(new NodePose3D(state.Position, rot, Vector3.One));

            // CameraState3D.FieldOfView is in degrees; the Camera3D component's Fov is in
            // radians.
            camera.Fov = state.FieldOfView * (MathF.PI / 180f);
            camera.Near = state.NearClip;
            camera.Far = state.FarClip;
        }
    }

    /// <summary>
    /// Apply a Dutch (roll) tilt to a camera orientation. <paramref name="dutchDegrees"/>
    /// is a roll about the camera's local forward (+Z) axis; the negative sign makes a
    /// positive Dutch angle read as a clockwise tilt from the viewer's perspective
    /// (convention: forward = local -Z view direction, up = +Y, right = +X, right-handed).
    /// A roll about the view axis never changes where the camera looks. Pure and
    /// allocation-free so it is unit-testable without a native camera.
    /// </summary>
    internal static Quaternion ApplyDutch(Quaternion rotation, float dutchDegrees)
    {
        RuntimeReferenceGuards.RequireFinite(rotation, nameof(rotation));
        RuntimeReferenceGuards.RequireFinite(dutchDegrees, nameof(dutchDegrees));
        return rotation * Quaternion.CreateFromAxisAngle(
            Vector3.UnitZ,
            -dutchDegrees * (MathF.PI / 180f));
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
