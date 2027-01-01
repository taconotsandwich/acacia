namespace Acacia.Editor.Terrain3D;

/// <summary>How a 3D terrain brush weakens from its centre to its radius.</summary>
public enum Terrain3DFalloff
{
    /// <summary>Full strength everywhere inside the radius.</summary>
    Constant = 0,

    /// <summary>Full strength at the centre, falling in a straight line to none at the radius.</summary>
    Linear = 1,

    /// <summary>Full strength at the centre, easing out to none at the radius.</summary>
    Smooth = 2,
}
