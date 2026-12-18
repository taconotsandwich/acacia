using System.Numerics;
#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_CAMERAS
using Acacia.Engine.Cameras;
#endif

namespace Acacia.Engine.Rendering;

public readonly record struct CameraViewport(float X, float Y, float Width, float Height)
{
    public static CameraViewport Full => new(0.0f, 0.0f, 1.0f, 1.0f);

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    internal static CameraViewport FromNative(FfiCamera3D data)
    {
        return new CameraViewport(data.ViewportX, data.ViewportY, data.ViewportWidth, data.ViewportHeight);
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    internal static CameraViewport FromNative(FfiCamera2D data)
    {
        return new CameraViewport(data.ViewportX, data.ViewportY, data.ViewportWidth, data.ViewportHeight);
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING3D
    internal void WriteTo(ref FfiCamera3D data)
    {
        data.ViewportX = X;
        data.ViewportY = Y;
        data.ViewportWidth = Width;
        data.ViewportHeight = Height;
    }
#endif

#if !ACACIA_ENGINE_PACKAGE_FILTERED || ACACIA_ENGINE_PACKAGE_ACACIA_RENDERING2D
    internal void WriteTo(ref FfiCamera2D data)
    {
        data.ViewportX = X;
        data.ViewportY = Y;
        data.ViewportWidth = Width;
        data.ViewportHeight = Height;
    }
#endif

    public CameraViewport Sanitized()
    {
        if (!float.IsFinite(X) || !float.IsFinite(Y) || !float.IsFinite(Width) || !float.IsFinite(Height))
            return Full;

        float x = Math.Clamp(X, 0.0f, 1.0f);
        float y = Math.Clamp(Y, 0.0f, 1.0f);
        float width = Width > 0.0f ? Math.Min(Width, 1.0f - x) : 1.0f;
        float height = Height > 0.0f ? Math.Min(Height, 1.0f - y) : 1.0f;
        return width <= 0.0f || height <= 0.0f ? Full : new CameraViewport(x, y, width, height);
    }

    internal void Validate(string name)
    {
        RuntimeReferenceGuards.RequireFinite((Vector4)this, name);
        if (X < 0f || X > 1f)
            throw new ArgumentOutOfRangeException(name, this, $"{name}.X must be in [0, 1].");
        if (Y < 0f || Y > 1f)
            throw new ArgumentOutOfRangeException(name, this, $"{name}.Y must be in [0, 1].");
        if (Width <= 0f || Height <= 0f)
            throw new ArgumentOutOfRangeException(name, this, $"{name} width and height must be greater than zero.");
        if (X + Width > 1f || Y + Height > 1f)
            throw new ArgumentOutOfRangeException(name, this, $"{name} must fit within the normalized render target.");
    }

    public static implicit operator Vector4(CameraViewport viewport) =>
        new Vector4(viewport.X, viewport.Y, viewport.Width, viewport.Height);

    public static explicit operator CameraViewport(Vector4 viewport) =>
        new CameraViewport(viewport.X, viewport.Y, viewport.Z, viewport.W);
}
