#nullable enable

namespace Acacia.Engine.Post;

/// <summary>
/// The anti-aliasing option a game sets at runtime, such as from its options menu, over the mode of each
/// renderer's anti-aliasing feature. Nothing saves it: a game applies its saved choice through it, usually in
/// <c>Awake</c>.
/// </summary>
public static class AntiAliasing
{
    /// <summary>
    /// The mode every camera smooths edges with from the next frame drawn, under each camera's own overrides, or
    /// <c>null</c> for each renderer's mode. It reaches only renderers whose anti-aliasing feature is on: a
    /// renderer that authors <see cref="AntiAliasingMode.None"/> draws no anti-aliasing pass to switch. The
    /// pass smooths what the renderer drew before its composite; nothing drawn into the output itself, such as
    /// the screen overlay UI a renderer without depth draws after the composite, is smoothed.
    /// </summary>
    public static AntiAliasingMode? Mode
    {
        get
        {
            unsafe
            {
                int mode;
                ThrowIfFailed(
                    NativeMethods.acacia_anti_aliasing_get_mode((nint)(&mode)),
                    "Failed to read the anti-aliasing mode"
                );
                return mode < 0 ? null : (AntiAliasingMode)mode;
            }
        }
        set
        {
            if (value is { } mode)
                EnumGuards.ThrowIfUndefined(mode, nameof(value));
            ThrowIfFailed(
                NativeMethods.acacia_anti_aliasing_set_mode(value is { } set ? (int)set : -1),
                "Failed to set the anti-aliasing mode"
            );
        }
    }

    private static void ThrowIfFailed(StatusCode status, string context)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe(context, status));
    }
}
