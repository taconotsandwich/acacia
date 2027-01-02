namespace Acacia.Engine.Rendering;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
/// <summary>Color space used by the rendering pipeline.</summary>
public enum ColorSpace : byte
{
    Linear,
    Gamma,
}
#endif
