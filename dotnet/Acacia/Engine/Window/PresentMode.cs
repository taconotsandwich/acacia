namespace Acacia.Engine.Window;

/// <summary>
/// How a window hands its finished frames to the display. A surface offers only some of these. When it lacks the
/// mode asked for, the renderer presents in the first mode it has from that mode's list: <see cref="Off"/>, then
/// <see cref="Mailbox"/>, <see cref="Adaptive"/> and <see cref="On"/>; <see cref="On"/>, then
/// <see cref="Adaptive"/>; <see cref="Adaptive"/>, then <see cref="On"/>; <see cref="Mailbox"/>, then
/// <see cref="Off"/>, <see cref="Adaptive"/> and <see cref="On"/>. Every list holds <see cref="On"/>, which every
/// surface presents. The window keeps reporting the mode asked for, not the one its surface took.
/// </summary>
public enum PresentMode : byte
{
    /// <summary>
    /// Each frame shows as soon as it is ready, without waiting for the display's refresh: frames can tear, and the
    /// frame rate is not capped.
    /// </summary>
    Off = 0,

    /// <summary>
    /// Each frame waits for the display's next refresh: frames never tear, and the frame rate follows the refresh
    /// rate.
    /// </summary>
    On = 1,

    /// <summary>
    /// Frames wait for the refresh as with <see cref="On"/>, but one that misses its refresh shows at once, so a late
    /// frame tears rather than waits.
    /// </summary>
    Adaptive = 2,

    /// <summary>
    /// The newest finished frame shows at each refresh, replacing an older one still waiting: frames never tear, and
    /// the frame rate is not capped.
    /// </summary>
    Mailbox = 3,
}
