#nullable enable
namespace Acacia.Engine;

/// <summary>
/// Layer membership component for 2D physics. Holds a 32-bit mask of layers
/// this entity belongs to. Pair this with the global collision matrix to
/// control which other entities it interacts with.
/// </summary>
public sealed partial class Layers2D : Component2D
{
    internal Layers2D(EntityRef entity) { Entity = entity; Transform2D = Transform2D.For(entity.Inner); }

    /// <summary>Raw layer membership bitmask.</summary>
    public uint Bits
    {
        get { unsafe { FfiLayers2D data; NativeMethods.acacia_entity_get_layers_2d(Entity.Inner, (nint)(&data)); return data.Bits; } }
        set { unsafe { var data = new FfiLayers2D { Bits = value }; NativeMethods.acacia_entity_set_layers_2d(Entity.Inner, (nint)(&data)); } }
    }

    /// <summary>Add a layer to the membership mask.</summary>
    public void Add(int layer) => Bits |= 1u << layer;

    /// <summary>Remove a layer from the membership mask.</summary>
    public void Remove(int layer) => Bits &= ~(1u << layer);

    /// <summary>Whether the given layer is in the membership mask.</summary>
    public bool Contains(int layer) => (Bits & (1u << layer)) != 0;
}

/// <summary>
/// Static API over the global 2D collision matrix. The matrix controls which
/// pairs of layers can collide.
/// </summary>
public static class CollisionMatrix2D
{
    /// <summary>Whether layers <paramref name="layerA"/> and <paramref name="layerB"/> can collide.</summary>
    public static bool CanCollide(int layerA, int layerB)
    {
        unsafe
        {
            byte result = 0;
            NativeMethods.acacia_collision_matrix_2d_get((byte)layerA, (byte)layerB, (nint)(&result));
            return result != 0;
        }
    }

    /// <summary>Set whether the two layers collide.</summary>
    public static void Set(int layerA, int layerB, bool canCollide) =>
        NativeMethods.acacia_collision_matrix_2d_set((byte)layerA, (byte)layerB, canCollide ? (byte)1 : (byte)0);

    /// <summary>Enable collisions between the two layers (sets both directions).</summary>
    public static void Enable(int layerA, int layerB) =>
        NativeMethods.acacia_collision_matrix_2d_enable((byte)layerA, (byte)layerB);

    /// <summary>Disable collisions between the two layers (clears both directions).</summary>
    public static void Disable(int layerA, int layerB) =>
        NativeMethods.acacia_collision_matrix_2d_disable((byte)layerA, (byte)layerB);
}
