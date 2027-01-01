#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>Screen resolution in physical pixels, updated by the window and runtime host.</summary>
public readonly record struct ScreenSize(int Width, int Height)
{
    /// <summary>The current screen resolution in physical pixels.</summary>
    [NoRustTwin("Rust scripts read the ScreenSize resource through ScriptCtx::resource::<ScreenSize>().")]
    public static unsafe ScreenSize Current
    {
        get
        {
            uint width = 0;
            uint height = 0;
            StatusCode status = NativeMethods.acacia_screen_size_get((nint)(&width), (nint)(&height));
            if (status != StatusCode.Ok)
            {
                throw new InvalidOperationException(NativeErrors.Describe("Failed to read current ScreenSize", status));
            }
            return new ScreenSize(checked((int)width), checked((int)height));
        }
    }
}
