namespace Acacia.Engine.Animation;

/// <summary>Why a montage did not jump to a section.</summary>
public enum MontageSectionError : byte
{
    /// <summary>The playback is not the active montage of any slot.</summary>
    NotActive = 0,

    /// <summary>The montage has no such section.</summary>
    UnknownSection = 1,
}
