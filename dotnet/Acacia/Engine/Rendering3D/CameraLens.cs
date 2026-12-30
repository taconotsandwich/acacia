namespace Acacia.Engine.Rendering3D;

/// <summary>
/// The lens a <see cref="Camera3D"/> carries. Its field of view and clip planes frame the view; its aperture feeds
/// <see cref="ExposureMode.Physical"/> exposure; the depth-of-field effect reads the rest.
/// </summary>
/// <param name="FieldOfView">
/// Vertical field of view in radians, in (0, PI). A perspective projection draws with it; an orthographic one keeps
/// it unused.
/// </param>
/// <param name="NearClip">Distance to the near clip plane, above zero.</param>
/// <param name="FarClip">Distance to the far clip plane, beyond <paramref name="NearClip"/>.</param>
/// <param name="SensorHeight">Sensor height in millimetres; 24 is a full-frame sensor.</param>
/// <param name="Aperture">Aperture as an f-number.</param>
/// <param name="FocusDistance">Distance to the plane in focus, in metres.</param>
/// <param name="BladeCount">
/// Number of aperture blades, at least 3. Depth of field spreads out-of-focus highlights into a polygon of as many
/// sides.
/// </param>
/// <param name="BladeRotation">
/// Rotation of the aperture blades, in degrees anticlockwise. At 0 one corner of an out-of-focus highlight points
/// straight up.
/// </param>
public readonly record struct CameraLens(
    float FieldOfView,
    float NearClip,
    float FarClip,
    float SensorHeight,
    float Aperture,
    float FocusDistance,
    int BladeCount,
    float BladeRotation
)
{
    /// <summary>
    /// A 60 degree view clipped from 0.1 to 1000, through a full-frame f/2.8 lens focused at 10 m with five blades.
    /// </summary>
    public static CameraLens Default => new(MathF.PI / 3.0f, 0.1f, 1000.0f, 24.0f, 2.8f, 10.0f, 5, 0.0f);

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
        return new CameraLens(
            data.LensFieldOfView,
            data.LensNearClip,
            data.LensFarClip,
            data.LensSensorHeight,
            data.LensAperture,
            data.LensFocusDistance,
            (int)data.LensBladeCount,
            data.LensBladeRotation
        );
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
    }

    internal static void RequireFieldOfView(float value, string name)
    {
        if (!float.IsFinite(value) || value <= 0f || value >= MathF.PI)
            throw new ArgumentOutOfRangeException(name, value, $"{name} must be finite and in (0, PI) radians.");
    }
}
