namespace Acacia.Engine.Window;

/// <summary>
/// The shape of a window's pointer. The platform draws its own cursor for each shape, so the same shape looks at home
/// on every system.
/// </summary>
public enum CursorIcon : byte
{
    /// <summary>The platform's ordinary pointer, usually an arrow.</summary>
    Default = 0,

    /// <summary>A pointing hand, over something a click activates.</summary>
    Pointer = 1,

    /// <summary>An I-beam, over text that can be selected or edited.</summary>
    Text = 2,

    /// <summary>A cross, for picking a precise point.</summary>
    Crosshair = 3,

    /// <summary>Arrows in four directions, over something that can be moved.</summary>
    Move = 4,

    /// <summary>An open hand, over something that can be grabbed.</summary>
    Grab = 5,

    /// <summary>A closed hand, while something is held.</summary>
    Grabbing = 6,

    /// <summary>A barred circle, where the action is not allowed.</summary>
    NotAllowed = 7,

    /// <summary>The platform's busy sign: the game cannot take input.</summary>
    Wait = 8,

    /// <summary>The ordinary pointer with a busy sign: the game works and still takes input.</summary>
    Progress = 9,

    /// <summary>The ordinary pointer with a question mark, over something that explains itself.</summary>
    Help = 10,

    /// <summary>A horizontal double arrow, over an edge that moves left and right.</summary>
    EwResize = 11,

    /// <summary>A vertical double arrow, over an edge that moves up and down.</summary>
    NsResize = 12,

    /// <summary>A diagonal double arrow, over a top-right or bottom-left corner.</summary>
    NeswResize = 13,

    /// <summary>A diagonal double arrow, over a top-left or bottom-right corner.</summary>
    NwseResize = 14,

    /// <summary>A horizontal double arrow split by a bar, over a column divider.</summary>
    ColResize = 15,

    /// <summary>A vertical double arrow split by a bar, over a row divider.</summary>
    RowResize = 16,

    /// <summary>No pointer at all.</summary>
    Hidden = 17,
}
