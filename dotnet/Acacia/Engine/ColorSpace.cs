namespace Acacia.Engine;

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING
/// <summary>Color space used by the rendering pipeline.</summary>
public enum ColorSpace
{
    Linear,
    Gamma,
}
#endif
