#nullable enable

namespace Acacia.Engine.Rendering2D;

/// <summary>Project-wide conversion from source pixels to 2D world units.</summary>
public readonly record struct PixelsPerUnit(float Value)
{
    /// <summary>The current project-wide pixels per world unit value.</summary>
    [NoRustTwin("Rust scripts read the PixelsPerUnit resource through ScriptCtx::resource::<PixelsPerUnit>().")]
    public static unsafe PixelsPerUnit Current
    {
        get
        {
            float value = 0.0f;
            StatusCode status = NativeMethods.acacia_pixels_per_unit_get((nint)(&value));
            if (status != StatusCode.Ok)
            {
                throw new InvalidOperationException(
                    NativeErrors.Describe("Failed to read current PixelsPerUnit", status)
                );
            }
            return new PixelsPerUnit(value);
        }
    }
}
