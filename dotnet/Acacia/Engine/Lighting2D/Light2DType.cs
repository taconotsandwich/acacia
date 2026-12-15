namespace Acacia.Engine.Lighting2D;

/// <summary>
/// Discriminator values for <see cref="FfiLight2D.LightType"/>.
/// Must match <c>FfiLightType2D</c> in <c>crates/acacia-scripting-core/src/types.rs</c>.
/// </summary>
internal enum Light2DType : int
{
    Point = 0,
    Directional = 1,
    Ambient = 2,
}
