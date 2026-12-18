namespace Acacia.Engine.Rendering3D;

/// <summary>
/// The physical lens a <see cref="Camera3D"/> carries. Its aperture feeds
/// <see cref="ExposureMode.Physical"/> exposure; the depth-of-field effect
/// reads the rest.
/// </summary>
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
    float SensorHeight,
    float Aperture,
    float FocusDistance,
    int BladeCount,
    float BladeRotation
)
{
    /// <summary>A full-frame f/2.8 lens focused at 10 m with five blades.</summary>
    public static CameraLens Default => new(24.0f, 2.8f, 10.0f, 5, 0.0f);

    internal static CameraLens FromNative(FfiCamera3D data)
    {
        return new CameraLens(
            data.LensSensorHeight,
            data.LensAperture,
            data.LensFocusDistance,
            (int)data.LensBladeCount,
            data.LensBladeRotation
        );
    }

    internal void WriteTo(ref FfiCamera3D data)
    {
        data.LensSensorHeight = SensorHeight;
        data.LensAperture = Aperture;
        data.LensFocusDistance = FocusDistance;
        data.LensBladeCount = (uint)BladeCount;
        data.LensBladeRotation = BladeRotation;
    }

    internal void Validate(string name)
    {
        RuntimeReferenceGuards.RequirePositive(SensorHeight, $"{name}.{nameof(SensorHeight)}");
        RuntimeReferenceGuards.RequirePositive(Aperture, $"{name}.{nameof(Aperture)}");
        RuntimeReferenceGuards.RequirePositive(FocusDistance, $"{name}.{nameof(FocusDistance)}");
        if (BladeCount < 3)
            throw new ArgumentOutOfRangeException(name, this, $"{name}.{nameof(BladeCount)} must be at least 3.");
        RuntimeReferenceGuards.RequireFinite(BladeRotation, $"{name}.{nameof(BladeRotation)}");
    }
}
