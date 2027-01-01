using Acacia.Engine.Cameras;
using Acacia.Engine.Rendering3D;

namespace Acacia.Engine.Cameras3D;

/// <summary>
/// A lightweight camera that declares intent ("be here, look this way, with this
/// lens") without owning any camera hardware. A single <see cref="CameraBrain3D"/>
/// on the real camera entity resolves which <see cref="VirtualCamera3D"/> is live and
/// blends between them.
/// <para>
/// Evaluation is a straight passthrough: the world pose comes from this entity's
/// <see cref="Component3D.Transform3D"/> and the lens from the inspector fields.
/// It does not apply a Body/Aim/Noise pipeline.
/// </para>
/// <para>
/// Enabled instances register themselves in a process-wide list via
/// <see cref="IOnEnable"/>/<see cref="IOnDisable"/> so the brain can enumerate
/// candidates without scanning the world. <see cref="IOnDestroy"/> also deregisters,
/// so a VCam destroyed while still enabled does not leak a stale registry entry.
/// </para>
/// </summary>
[Icon(EditorIcons.Camera)]
public sealed partial class VirtualCamera3D : AcaciaScript3D, IOnEnable, IOnDisable, IOnDestroy
{
    private static readonly VirtualCameraRegistry<VirtualCamera3D> Registry = new();

    // -- Identity --

    /// <summary>Higher priority wins. Ties broken by the lower entity.</summary>
    public int Priority;

    /// <summary>Channel(s) this vcam broadcasts on. A brain considers it when its ChannelMask overlaps.</summary>
    public CameraChannel OutputChannel = CameraChannel.Default;

    // -- Lens --

    /// <summary>Roll angle ("Dutch tilt"), in radians.</summary>
    public float Dutch = 0f;

    // Script fields cannot hold a CameraLens, so Lens reads and writes its parts. The
    // initializers are CameraLens.Default.
    [SerializeField]
    private float _lensFieldOfView = MathF.PI / 3f;

    [SerializeField]
    private float _lensNearClip = 0.1f;

    [SerializeField]
    private float _lensFarClip = 1000f;

    [SerializeField]
    private float _lensSensorHeight = 24f;

    [SerializeField]
    private float _lensAperture = 2.8f;

    [SerializeField]
    private float _lensFocusDistance = 10f;

    [SerializeField]
    private int _lensBladeCount = 5;

    [SerializeField]
    private float _lensBladeRotation = 0f;

    [SerializeField]
    private float _lensBladeCurvature = 0f;

    /// <summary>
    /// The lens the live camera takes from this virtual camera: field of view, clip planes,
    /// sensor, aperture, focus and aperture blades.
    /// </summary>
    public CameraLens Lens
    {
        get =>
            new()
            {
                FieldOfView = _lensFieldOfView,
                NearClip = _lensNearClip,
                FarClip = _lensFarClip,
                SensorHeight = _lensSensorHeight,
                Aperture = _lensAperture,
                FocusDistance = _lensFocusDistance,
                BladeCount = _lensBladeCount,
                BladeRotation = _lensBladeRotation,
                BladeCurvature = _lensBladeCurvature,
            };
        set
        {
            value.Validate(nameof(value));
            _lensFieldOfView = value.FieldOfView;
            _lensNearClip = value.NearClip;
            _lensFarClip = value.FarClip;
            _lensSensorHeight = value.SensorHeight;
            _lensAperture = value.Aperture;
            _lensFocusDistance = value.FocusDistance;
            _lensBladeCount = value.BladeCount;
            _lensBladeRotation = value.BladeRotation;
            _lensBladeCurvature = value.BladeCurvature;
        }
    }

    /// <summary>
    /// All currently enabled virtual cameras, in registration order. The brain reads
    /// this each frame to gather blend candidates; the lifecycle callbacks manage
    /// membership.
    /// </summary>
    internal static IReadOnlyList<VirtualCamera3D> All => Registry.All;

    void IOnEnable.OnEnable() => Registry.Register(this);

    void IOnDisable.OnDisable() => Registry.Deregister(this);

    void IOnDestroy.OnDestroy() => Registry.Deregister(this);

    internal static void ResetForPlayExit() => Registry.Reset();

    /// <summary>
    /// Compute this VCam's camera state as a passthrough of the entity's world pose
    /// and configured lens, without a Body/Aim/Noise pipeline.
    /// </summary>
    internal CameraState3D Evaluate()
    {
        CinemachineGuards.RequireCameraChannel(OutputChannel, nameof(OutputChannel));
        RuntimeReferenceGuards.RequireFinite(Dutch, nameof(Dutch));
        CameraLens lens = Lens;
        lens.Validate(nameof(Lens));
        EntityGuards.EnsureAlive(Entity);

        if (Transform3D is null)
            throw new InvalidOperationException(
                "VirtualCamera3D must be attached to a 3D transform before evaluation."
            );

        return new CameraState3D
        {
            Position = Transform3D.WorldPosition,
            Rotation = Transform3D.WorldRotation,
            Dutch = Dutch,
            Lens = lens,
        };
    }

    /// <summary>
    /// Test-only hook to clear the process-wide registry between unit tests, since the
    /// registry is static and persists across test cases in the same process.
    /// </summary>
    internal static void ClearRegistryForTests()
    {
        ResetForPlayExit();
    }
}
