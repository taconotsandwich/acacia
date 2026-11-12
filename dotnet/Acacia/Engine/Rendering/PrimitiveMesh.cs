using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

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

/// <summary>
/// Creates renderable primitive meshes at runtime without authored assets.
/// Each call builds the geometry natively and registers it with the asset
/// server, returning an <see cref="AssetRef{MeshAsset}"/> that can be assigned
/// to a <see cref="MeshFilter3D.Mesh"/>.
/// </summary>
public static class PrimitiveMesh
{
    /// <summary>Create a unit cube mesh.</summary>
    public static AssetRef<MeshAsset> Cube() => Create(PrimitiveKind.Cube, 0, 0);

    /// <summary>Create a 1x1 Y-up plane mesh.</summary>
    public static AssetRef<MeshAsset> Plane() => Create(PrimitiveKind.Plane, 0, 0);

    /// <summary>
    /// Create a UV sphere mesh. <paramref name="sectors"/> controls longitudinal
    /// subdivisions and <paramref name="rings"/> controls latitudinal subdivisions.
    /// </summary>
    public static AssetRef<MeshAsset> Sphere(uint sectors = 32, uint rings = 16) =>
        Create(PrimitiveKind.Sphere, sectors, rings);

    /// <summary>
    /// Create a capsule mesh. <paramref name="sectors"/> controls circumferential
    /// subdivisions and <paramref name="halfStacks"/> controls the ring count of
    /// each hemisphere cap.
    /// </summary>
    public static AssetRef<MeshAsset> Capsule(uint sectors = 32, uint halfStacks = 8) =>
        Create(PrimitiveKind.Capsule, sectors, halfStacks);

    /// <summary>
    /// Create a primitive mesh of the given kind. <paramref name="param0"/> and
    /// <paramref name="param1"/> carry subdivision counts for sphere
    /// (sectors, rings) and capsule (sectors, half-stacks); they are ignored for
    /// cube and plane.
    /// </summary>
    public static unsafe AssetRef<MeshAsset> Create(PrimitiveKind kind, uint param0, uint param1)
    {
        EnumGuards.ThrowIfUndefined(kind, nameof(kind));
        ValidateParameters(kind, param0, param1);

        var id = AssetId.From(Guid.NewGuid());
        byte* idBytes = stackalloc byte[16];
        UuidConvert.ToBigEndian(id.Value, new Span<byte>(idBytes, 16));

        StatusCode status = NativeMethods.acacia_mesh_create_primitive(
            (byte)kind,
            param0,
            param1,
            (nint)idBytes);
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe($"Primitive mesh creation failed for {kind}", status));

        return AssetRef<MeshAsset>.From(id);
    }

    private static void ValidateParameters(PrimitiveKind kind, uint param0, uint param1)
    {
        switch (kind)
        {
            case PrimitiveKind.Cube:
            case PrimitiveKind.Plane:
                return;
            case PrimitiveKind.Sphere:
                if (param0 < 3)
                    throw new ArgumentOutOfRangeException(nameof(param0), param0, "Sphere sectors must be at least 3.");
                if (param1 < 2)
                    throw new ArgumentOutOfRangeException(nameof(param1), param1, "Sphere rings must be at least 2.");
                return;
            case PrimitiveKind.Capsule:
                if (param0 < 3)
                    throw new ArgumentOutOfRangeException(nameof(param0), param0, "Capsule sectors must be at least 3.");
                if (param1 < 1)
                    throw new ArgumentOutOfRangeException(nameof(param1), param1, "Capsule half-stacks must be at least 1.");
                return;
        }
    }
}
