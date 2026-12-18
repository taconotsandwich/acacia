namespace Acacia.Engine.Rendering3D;

/// <summary>Built-in primitive mesh shapes that can be created at runtime.</summary>
public enum PrimitiveKind : byte
{
    /// <summary>Unit cube centered at the origin.</summary>
    Cube = 0,

    /// <summary>1x1 Y-up plane centered at the origin.</summary>
    Plane = 1,

    /// <summary>UV sphere of radius 0.5 centered at the origin.</summary>
    Sphere = 2,

    /// <summary>Capsule (radius 0.25, half-height 0.5) centered at the origin.</summary>
    Capsule = 3,
}
