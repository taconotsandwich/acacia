using System.Runtime.InteropServices;

namespace Acacia.Engine.Lighting2D;

/// <summary>
/// Discriminator values for <see cref="FfiLight2D.LightType"/>.
/// Must match <c>FfiLight2DType</c> in <c>crates/acacia-scripting-core/src/types.rs</c>.
/// </summary>
internal enum Light2DType : int
{
    Point = 0,
    Directional = 1,
    Ambient = 2,
}

/// <summary>
/// C ABI mirror of <c>FfiLight2D</c> from <c>crates/acacia-scripting-core/src/types.rs</c>.
///
/// All fields are present regardless of <see cref="Light2DType"/>; callers
/// should zero-initialize fields that are not relevant to the active type.
///
/// Layout on all supported targets (x64 and ARM64, little-endian):
/// <list type="bullet">
/// <item>Offset 0 — <c>LightType</c> (i32, 4 bytes)</item>
/// <item>Offset 4 — <c>ColorR</c>, <c>ColorG</c>, <c>ColorB</c> (3 × f32)</item>
/// <item>Offset 16 — <c>Intensity</c> (f32)</item>
/// <item>Offset 20 — <c>Radius</c>, <c>Falloff</c> (2 × f32, PointLight2D)</item>
/// <item>Offset 28 — <c>DirectionX</c>, <c>DirectionY</c> (2 × f32, DirectionalLight2D)</item>
/// <item>Offset 36 — <c>Enabled</c> (u8)</item>
/// <item>Offset 37–39 — implicit trailing padding to align the struct to 4 bytes</item>
/// </list>
/// Total size: 40 bytes.
/// </summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FfiLight2D
{
    public Light2DType LightType;
    public float ColorR;
    public float ColorG;
    public float ColorB;
    public float Intensity;
    /// <summary>PointLight2D attenuation cutoff in world units.</summary>
    public float Radius;
    /// <summary>PointLight2D falloff exponent (1 = linear, 2 = quadratic).</summary>
    public float Falloff;
    /// <summary>DirectionalLight2D normalized direction X.</summary>
    public float DirectionX;
    /// <summary>DirectionalLight2D normalized direction Y.</summary>
    public float DirectionY;
    /// <summary>0 = disabled, non-zero = enabled.</summary>
    public byte Enabled;
}
