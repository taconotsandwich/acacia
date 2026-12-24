namespace Acacia.Engine.UI;

/// <summary>
/// How the player asked UI to be shown: text larger or smaller than its initial size, and less motion. Each resolves
/// the way a browser resolves the user's font size and <c>prefers-reduced-motion</c>, from the first of these that
/// has a value: what a script set; the player's system-wide setting, where the project's player settings follow it
/// and the platform reports one; the project's default. The engine never saves what a script set: a game that offers
/// these in its options menu saves the choice with its own options and sets it again when it starts.
/// </summary>
public static class UIMediaPreferences
{
    /// <summary>
    /// How many times its initial size text is shown at. The root element's font size starts from it, so
    /// <c>rem</c>, <c>em</c> and percentage sizes follow it; <c>px</c> sizes, the author's absolute sizes, do not.
    /// Setting it holds over the system setting and the project's default until <see cref="ResetTextScale"/>.
    /// </summary>
    /// <exception cref="ArgumentOutOfRangeException">The value set is not a finite number above zero.</exception>
    public static float TextScale
    {
        get
        {
            unsafe
            {
                float scale = 0f;
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_ui_media_preferences_get_text_scale((IntPtr)(&scale)),
                    "UIMediaPreferences.TextScale get failed"
                );
                return scale;
            }
        }
        set
        {
            RuntimeReferenceGuards.RequirePositive(value, nameof(value));
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_ui_media_preferences_set_text_scale(value),
                "UIMediaPreferences.TextScale set failed"
            );
        }
    }

    /// <summary>
    /// Drop the text scale a script set, so the player's system-wide setting or the project's default decides it
    /// again.
    /// </summary>
    public static void ResetTextScale()
    {
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_ui_media_preferences_reset_text_scale(),
            "UIMediaPreferences.ResetTextScale failed"
        );
    }

    /// <summary>
    /// Whether motion is reduced: <c>prefers-reduced-motion: reduce</c> matches, and CSS transitions and animations
    /// finish at once. Setting it holds over the system setting and the project's default until
    /// <see cref="ResetReducedMotion"/>.
    /// </summary>
    public static bool ReducedMotion
    {
        get
        {
            unsafe
            {
                byte reduced = 0;
                NativeErrors.ThrowIfFailed(
                    NativeMethods.acacia_ui_media_preferences_get_reduced_motion((IntPtr)(&reduced)),
                    "UIMediaPreferences.ReducedMotion get failed"
                );
                return RuntimeReferenceGuards.ReadBoolByte(reduced, nameof(ReducedMotion));
            }
        }
        set =>
            NativeErrors.ThrowIfFailed(
                NativeMethods.acacia_ui_media_preferences_set_reduced_motion(value ? (byte)1 : (byte)0),
                "UIMediaPreferences.ReducedMotion set failed"
            );
    }

    /// <summary>
    /// Drop the reduced motion a script set, so the player's system-wide setting or the project's default decides
    /// it again.
    /// </summary>
    public static void ResetReducedMotion()
    {
        NativeErrors.ThrowIfFailed(
            NativeMethods.acacia_ui_media_preferences_reset_reduced_motion(),
            "UIMediaPreferences.ResetReducedMotion failed"
        );
    }
}
