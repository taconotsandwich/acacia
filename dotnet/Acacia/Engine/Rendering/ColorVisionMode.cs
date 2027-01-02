#nullable enable

namespace Acacia.Engine.Rendering;

/// <summary>What <see cref="ColorVision"/> does to the frame.</summary>
public enum ColorVisionMode : byte
{
    /// <summary>The frame is drawn as it is.</summary>
    Off = 0,

    /// <summary>The frame is drawn as a person with the deficiency sees it, for testing a game's colors.</summary>
    Simulate = 1,

    /// <summary>
    /// The frame's colors shift so a person with the deficiency tells apart the ones they would confuse.
    /// </summary>
    Correct = 2,
}
