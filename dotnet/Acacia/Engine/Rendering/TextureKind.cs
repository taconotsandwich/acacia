namespace Acacia.Engine.Rendering;

/// <summary>Which kind of texture a <see cref="TextureRef"/> names.</summary>
public enum TextureKind : byte
{
    /// <summary>An imported texture asset, named by its asset id.</summary>
    Asset = 1,

    /// <summary>An authored render texture asset, named by its asset id.</summary>
    RenderAsset = 2,

    /// <summary>A <c>RuntimeTexture</c> a script created and fills.</summary>
    Runtime = 3,

    /// <summary>A <c>RuntimeRenderTexture</c> a script created and renders into.</summary>
    Render = 4,
}
