namespace Acacia.Engine.Cloth;

/// <summary>Why the engine refused a call on a cloth.</summary>
public enum ClothConfigError : byte
{
    /// <summary>A setting is NaN or outside 0 to 1.</summary>
    OutOfUnitInterval = 0,

    /// <summary>A setting is NaN, infinite or negative.</summary>
    NegativeOrNonFinite = 1,

    /// <summary>A vector has a component that is NaN or infinite.</summary>
    NonFiniteVec3 = 2,

    /// <summary>The solver frequency is zero.</summary>
    ZeroSolverFrequency = 3,

    /// <summary>The node is dead or has no cloth.</summary>
    MissingCloth = 4,
}
