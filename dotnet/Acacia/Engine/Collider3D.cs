namespace Acacia.Engine;

public enum ColliderShapeType : byte
{
    Sphere = 0,
    Box = 1,
    Capsule = 2,
    Cylinder = 3,
    Cone = 4,
    ConvexHull = 5,
    TriMesh = 6,
    Heightfield = 7,
}

public enum CombineMode : byte
{
    Average = 0,
    Minimum = 1,
    Maximum = 2,
    Multiply = 3,
}

public abstract partial class Collider3D : Component3D
{
    internal Collider3D(EntityRef entity) { Entity = entity; Transform3D = Transform3D.For(entity.Inner); }

    /// <summary>The shape type of this collider (Box, Sphere, Capsule, etc.).</summary>
    public ColliderShapeType ShapeType
    {
        get { unsafe { byte t; NativeMethods.acacia_collider_get_type(Entity.Inner, (nint)(&t)); return (ColliderShapeType)t; } }
    }

    public System.Numerics.Vector3 Offset
    {
        get { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); return new System.Numerics.Vector3(data.Offset.X, data.Offset.Y, data.Offset.Z); } }
        set { value = PhysicsGuards.RequireFinite(value, nameof(value)); unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); data.Offset = new Vec3 { X = value.X, Y = value.Y, Z = value.Z }; NativeMethods.acacia_collider_props_set(Entity.Inner, (nint)(&data)); } }
    }

    [Range(0f, 1f)]
    public float Friction
    {
        get { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); return data.Friction; } }
        set { value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value)); unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); data.Friction = value; NativeMethods.acacia_collider_props_set(Entity.Inner, (nint)(&data)); } }
    }

    [Range(0f, 1f)]
    public float Restitution
    {
        get { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); return data.Restitution; } }
        set { value = RuntimeReferenceGuards.RequireUnitInterval(value, nameof(value)); unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); data.Restitution = value; NativeMethods.acacia_collider_props_set(Entity.Inner, (nint)(&data)); } }
    }

    [Range(0.01f, 100f)]
    public float Density
    {
        get { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); return data.Density; } }
        set { value = PhysicsGuards.RequirePositive(value, nameof(value)); unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); data.Density = value; NativeMethods.acacia_collider_props_set(Entity.Inner, (nint)(&data)); } }
    }

    [Range(0f, 0.1f)]
    public float ContactSkin
    {
        get { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); return data.ContactSkin; } }
        set { value = PhysicsGuards.RequireNonNegative(value, nameof(value)); unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); data.ContactSkin = value; NativeMethods.acacia_collider_props_set(Entity.Inner, (nint)(&data)); } }
    }

    public bool IsTrigger
    {
        get { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); return data.IsTrigger != 0; } }
        set { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); data.IsTrigger = value ? (byte)1 : (byte)0; NativeMethods.acacia_collider_props_set(Entity.Inner, (nint)(&data)); } }
    }

    public CombineMode FrictionCombine
    {
        get { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); return (CombineMode)data.FrictionCombine; } }
        set { value = PhysicsGuards.RequireCombineMode(value, nameof(value)); unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); data.FrictionCombine = (byte)value; NativeMethods.acacia_collider_props_set(Entity.Inner, (nint)(&data)); } }
    }

    public CombineMode RestitutionCombine
    {
        get { unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); return (CombineMode)data.RestitutionCombine; } }
        set { value = PhysicsGuards.RequireCombineMode(value, nameof(value)); unsafe { ColliderProps data; NativeMethods.acacia_collider_props_get(Entity.Inner, (nint)(&data)); data.RestitutionCombine = (byte)value; NativeMethods.acacia_collider_props_set(Entity.Inner, (nint)(&data)); } }
    }
}
