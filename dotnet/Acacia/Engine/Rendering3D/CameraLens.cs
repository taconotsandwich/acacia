namespace Acacia.Engine.Rendering3D;

/// <summary>
/// The lens a <see cref="Camera3D"/> carries. Its field of view and clip planes frame the view; its aperture feeds
/// <see cref="ExposureMode.Physical"/> exposure; the depth-of-field effect reads the rest.
/// </summary>
public readonly record struct CameraLens
{
    private const float DefaultFieldOfView = MathF.PI / 3.0f;
    private const float DefaultNearClip = 0.1f;
    private const float DefaultFarClip = 1000.0f;
    private const float DefaultSensorHeight = 24.0f;
    private const float DefaultAperture = 2.8f;
    private const float DefaultFocusDistance = 10.0f;
    private const int DefaultBladeCount = 5;

    private readonly float? _fieldOfView;
    private readonly float? _nearClip;
    private readonly float? _farClip;
    private readonly float? _sensorHeight;
    private readonly float? _aperture;
    private readonly float? _focusDistance;
    private readonly int? _bladeCount;

    /// <summary>
    /// Vertical field of view in radians, in (0, PI). A perspective projection draws with it; an orthographic one
    /// keeps it unused.
    /// </summary>
    public float FieldOfView
    {
        get => _fieldOfView ?? DefaultFieldOfView;
        init => _fieldOfView = Unset.Store(value, DefaultFieldOfView);
    }

    /// <summary>Distance to the near clip plane, above zero.</summary>
    public float NearClip
    {
        get => _nearClip ?? DefaultNearClip;
        init => _nearClip = Unset.Store(value, DefaultNearClip);
    }

    /// <summary>Distance to the far clip plane, beyond <see cref="NearClip"/>.</summary>
    public float FarClip
    {
        get => _farClip ?? DefaultFarClip;
        init => _farClip = Unset.Store(value, DefaultFarClip);
    }

    /// <summary>Sensor height in millimetres; 24 is a full-frame sensor.</summary>
    public float SensorHeight
    {
        get => _sensorHeight ?? DefaultSensorHeight;
        init => _sensorHeight = Unset.Store(value, DefaultSensorHeight);
    }

    /// <summary>Aperture as an f-number.</summary>
    public float Aperture
    {
        get => _aperture ?? DefaultAperture;
        init => _aperture = Unset.Store(value, DefaultAperture);
    }

    /// <summary>Distance to the plane in focus, in metres.</summary>
    public float FocusDistance
    {
        get => _focusDistance ?? DefaultFocusDistance;
        init => _focusDistance = Unset.Store(value, DefaultFocusDistance);
    }

    /// <summary>
    /// Number of aperture blades, at least 3. Depth of field spreads out-of-focus highlights into a shape of as many
    /// sides.
    /// </summary>
    public int BladeCount
    {
        get => _bladeCount ?? DefaultBladeCount;
        init => _bladeCount = Unset.Store(value, DefaultBladeCount);
    }

    /// <summary>
    /// Rotation of the aperture blades, in radians anticlockwise. At 0 one corner of an out-of-focus highlight points
    /// straight up.
    /// </summary>
    public float BladeRotation { get; init; }

    /// <summary>
    /// How far the aperture blades bulge the sides of an out-of-focus highlight, from 0, straight sides, to 1, a
    /// circle.
    /// </summary>
    public float BladeCurvature { get; init; }

    /// <summary>
    /// A 60 degree view clipped from 0.1 to 1000, through a full-frame f/2.8 lens focused at 10 m with five straight
    /// blades.
    /// </summary>
    public static CameraLens Default => default;

    /// <summary>
    /// The focal length in millimetres that gives this lens's sensor the vertical field of view
    /// <paramref name="fovY"/> in radians.
    /// </summary>
    public float FocalLengthForFov(float fovY)
    {
        RequireFieldOfView(fovY, nameof(fovY));
        return SensorHeight / (2.0f * MathF.Tan(fovY * 0.5f));
    }

    /// <summary>
    /// The vertical field of view in radians that a <paramref name="focalLength"/> in millimetres
    /// gives this lens's sensor.
    /// </summary>
    public float FovForFocalLength(float focalLength)
    {
        RuntimeReferenceGuards.RequirePositive(focalLength, nameof(focalLength));
        return 2.0f * MathF.Atan(SensorHeight / (2.0f * focalLength));
    }

    internal static CameraLens FromNative(FfiCamera3D data)
    {
        return new CameraLens
        {
            FieldOfView = data.LensFieldOfView,
            NearClip = data.LensNearClip,
            FarClip = data.LensFarClip,
            SensorHeight = data.LensSensorHeight,
            Aperture = data.LensAperture,
            FocusDistance = data.LensFocusDistance,
            BladeCount = (int)data.LensBladeCount,
            BladeRotation = data.LensBladeRotation,
            BladeCurvature = data.LensBladeCurvature,
        };
    }

    internal void WriteTo(ref FfiCamera3D data)
    {
        data.LensFieldOfView = FieldOfView;
        data.LensNearClip = NearClip;
        data.LensFarClip = FarClip;
        data.LensSensorHeight = SensorHeight;
        data.LensAperture = Aperture;
        data.LensFocusDistance = FocusDistance;
        data.LensBladeCount = (uint)BladeCount;
        data.LensBladeRotation = BladeRotation;
        data.LensBladeCurvature = BladeCurvature;
    }

    internal void Validate(string name)
    {
        RequireFieldOfView(FieldOfView, $"{name}.{nameof(FieldOfView)}");
        RuntimeReferenceGuards.RequirePositive(NearClip, $"{name}.{nameof(NearClip)}");
        RuntimeReferenceGuards.RequirePositive(FarClip, $"{name}.{nameof(FarClip)}");
        if (FarClip <= NearClip)
            throw new ArgumentOutOfRangeException(
                name,
                this,
                $"{name}.{nameof(FarClip)} must be greater than {name}.{nameof(NearClip)}."
            );
        RuntimeReferenceGuards.RequirePositive(SensorHeight, $"{name}.{nameof(SensorHeight)}");
        RuntimeReferenceGuards.RequirePositive(Aperture, $"{name}.{nameof(Aperture)}");
        RuntimeReferenceGuards.RequirePositive(FocusDistance, $"{name}.{nameof(FocusDistance)}");
        if (BladeCount < 3)
            throw new ArgumentOutOfRangeException(name, this, $"{name}.{nameof(BladeCount)} must be at least 3.");
        RuntimeReferenceGuards.RequireFinite(BladeRotation, $"{name}.{nameof(BladeRotation)}");
        if (!(BladeCurvature >= 0f && BladeCurvature <= 1f))
            throw new ArgumentOutOfRangeException(name, this, $"{name}.{nameof(BladeCurvature)} must be in [0, 1].");
    }

    internal static void RequireFieldOfView(float value, string name)
    {
        if (!float.IsFinite(value) || value <= 0f || value >= MathF.PI)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and in (0, PI) radians.");
    }
}
