#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>
/// Static helper class for GPU operations such as texture blitting.
/// </summary>
public static class Graphics
{
    internal static GraphicsRuntimeInfo RuntimeInfo => GraphicsRuntimeInfoJson.Load();

    /// <summary>
    /// Blit a source RuntimeTexture into a destination RenderTexture.
    /// </summary>
    public static void Blit(RuntimeTexture source, RenderTexture dest)
    {
        ArgumentNullException.ThrowIfNull(source);
        ArgumentNullException.ThrowIfNull(dest);
        ThrowIfFailed(NativeMethods.acacia_graphics_blit(source.Handle, dest.Handle));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Graphics.Blit failed", status));
    }
}
