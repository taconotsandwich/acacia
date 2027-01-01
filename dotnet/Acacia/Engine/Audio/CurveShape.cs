namespace Acacia.Engine.Audio;

/// <summary>How a fade or a curve moves between two values.</summary>
public enum CurveShape : byte
{
    Linear,

    /// <summary>Starts slow: the square of the progress.</summary>
    EaseIn,

    /// <summary>Settles slowly: <see cref="EaseIn"/> mirrored.</summary>
    EaseOut,
    SCurve,

    /// <summary>Rises fast and settles, over one decade.</summary>
    Log,

    /// <summary>Starts slow and rises late, over one decade.</summary>
    Exponential,

    /// <summary>Holds the left value until the next point.</summary>
    Constant,
}
