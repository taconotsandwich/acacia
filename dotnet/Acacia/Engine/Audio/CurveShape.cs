namespace Acacia.Engine.Audio;

/// <summary>How a curve moves between two values.</summary>
public enum CurveShape : byte
{
    Linear,

    /// <summary>Rises fast and settles, over one decade.</summary>
    Log,

    /// <summary>Starts slow and rises late, over one decade.</summary>
    Exponential,
    SCurve,

    /// <summary>Holds the left value until the next point.</summary>
    Constant,
}
