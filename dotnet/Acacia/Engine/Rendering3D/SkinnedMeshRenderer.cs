using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Renders a skinned mesh with skeletal animation support.</summary>
public sealed partial class SkinnedMeshRenderer : Renderer3D
{
    internal SkinnedMeshRenderer(Entity entity)
        : base(entity) { }

    private MaterialOverrides? _materialOverrides;

    /// <summary>
    /// The material property values this renderer draws in place of its material's own. Made once
    /// per wrapper; every wrapper of one entity names the same set.
    /// </summary>
    [NoRustTwin("Rust passes the renderer entity to the MaterialOverrides functions")]
    public MaterialOverrides MaterialOverrides => _materialOverrides ??= new MaterialOverrides(Entity);

    private BlendShapes? _blendShapes;

    /// <summary>
    /// The blend shapes of this renderer's mesh and the weights scripts set on them. Made once per
    /// wrapper; every wrapper of one entity names the same blend shapes.
    /// </summary>
    [NoRustTwin("Rust passes the renderer entity to the BlendShapes functions")]
    public BlendShapes BlendShapes => _blendShapes ??= new BlendShapes(Entity);

    /// <summary>
    /// The material drawn by this skinned mesh renderer: an authored material asset, assigned
    /// by reference (the engine loads it on demand). The material is shared by every renderer
    /// that names it; set values on <see cref="MaterialOverrides"/> to change what this
    /// renderer alone draws.
    /// </summary>
    public AssetRef<MaterialAsset> Material
    {
        get => AssetRef<MaterialAsset>.From(ReadRendererData().Material.ToGuid());
        set
        {
            RuntimeReferenceGuards.RequireAssetId(value.Id, nameof(value));
            FfiMeshRenderer data = ReadRendererData();
            data.Material = FfiAssetRef.FromGuid(value.Id.Value);
            WriteRendererData(data);
        }
    }

    public GlobalIllumination GlobalIllumination => ReadRendererData().GlobalIllumination;

    public float LightmapScale => ReadRendererData().LightmapScale;

    /// <summary>The sort layer the renderer draws in: a lower layer draws first.</summary>
    public SortLayer SortLayer
    {
        get => new(ReadRendererData().SortLayer);
        set
        {
            FfiMeshRenderer data = ReadRendererData();
            data.SortLayer = value.Index;
            WriteRendererData(data);
        }
    }

    /// <summary>Where the renderer draws within its <see cref="SortLayer"/>: a lower order draws first.</summary>
    public SortOrder SortOrder
    {
        get => new(ReadRendererData().SortOrder);
        set
        {
            FfiMeshRenderer data = ReadRendererData();
            data.SortOrder = value.Value;
            WriteRendererData(data);
        }
    }

    /// <summary>
    /// How this renderer participates in shadow-map and scene passes.
    /// <see cref="Rendering3D.ShadowCastingMode.On"/> uses front-face culling; use
    /// <see cref="Rendering3D.ShadowCastingMode.TwoSided"/> for single-sided shadow casters.
    /// </summary>
    public ShadowCastingMode ShadowCastingMode
    {
        get => ReadRendererData().ShadowCastingMode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiMeshRenderer data = ReadRendererData();
            data.ShadowCastingMode = value;
            WriteRendererData(data);
        }
    }

    /// <summary>
    /// Whether this surface receives direct shadow maps and screen-space contact shadows.
    /// Cloud shadows, baked lightmaps, reflection and light probes, and ambient light are unaffected.
    /// </summary>
    public bool ReceiveShadows
    {
        get => ReadBoolByte(ReadRendererData().ReceiveShadows, nameof(ReceiveShadows));
        set
        {
            FfiMeshRenderer data = ReadRendererData();
            data.ReceiveShadows = value ? (byte)1 : (byte)0;
            WriteRendererData(data);
        }
    }

    /// <summary>Number of skin matrices currently uploaded to this renderer.</summary>
    public int SkinMatrixCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(NativeMethods.acacia_skinned_mesh_renderer_get_skin_matrix_count(Entity, (nint)(&count)));
                return checked((int)count);
            }
        }
    }

    /// <summary>Number of joint influences, over every vertex, currently uploaded to this renderer.</summary>
    public int SkinInfluenceCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_skin_influence_count(Entity, (nint)(&count))
                );
                return checked((int)count);
            }
        }
    }

    /// <summary>Upload bone matrices and matching per-vertex influences.</summary>
    public void SetSkinning(ReadOnlySpan<Matrix4x4> skinMatrices, SkinInfluences influences)
    {
        ArgumentNullException.ThrowIfNull(influences);
        SetSkinMatrices(skinMatrices);
        SetSkinInfluences(influences);
    }

    /// <summary>Remove all bone matrices and per-vertex influences from this renderer.</summary>
    public void ClearSkinning()
    {
        ThrowIfFailed(NativeMethods.acacia_skinned_mesh_renderer_clear_skinning(Entity));
    }

    /// <summary>Upload bone matrices used to skin this renderer's mesh.</summary>
    public void SetSkinMatrices(ReadOnlySpan<Matrix4x4> skinMatrices)
    {
        float[] matrixData = new float[checked(skinMatrices.Length * 16)];
        for (int i = 0; i < skinMatrices.Length; i++)
        {
            RequireFinite(skinMatrices[i], $"skinMatrices[{i}]");
            WriteMatrixFields(skinMatrices[i], matrixData.AsSpan(i * 16, 16));
        }

        unsafe
        {
            if (matrixData.Length == 0)
            {
                ThrowIfFailed(NativeMethods.acacia_skinned_mesh_renderer_set_skin_matrices(Entity, nint.Zero, 0));
                return;
            }

            fixed (float* ptr = matrixData)
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_set_skin_matrices(
                        Entity,
                        (nint)ptr,
                        checked((uint)skinMatrices.Length)
                    )
                );
        }
    }

    /// <summary>Upload per-vertex joint indices and weights used to skin this renderer's mesh.</summary>
    public void SetSkinInfluences(SkinInfluences influences)
    {
        ArgumentNullException.ThrowIfNull(influences);
        ReadOnlySpan<SkinInfluence> all = influences.All;
        FfiSkinInfluence[] ffiInfluences = new FfiSkinInfluence[all.Length];
        for (int i = 0; i < all.Length; i++)
        {
            RequireSkinInfluence(all[i], $"influences[{i}]");
            ffiInfluences[i] = ToFfi(all[i]);
        }

        unsafe
        {
            fixed (byte* counts = influences.Counts)
            fixed (FfiSkinInfluence* ptr = ffiInfluences)
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_set_skin_influences(
                        Entity,
                        (nint)counts,
                        checked((uint)influences.Counts.Length),
                        (nint)ptr,
                        checked((uint)ffiInfluences.Length)
                    )
                );
        }
    }

    private unsafe FfiMeshRenderer ReadRendererData()
    {
        FfiMeshRenderer data;
        ThrowIfFailed(NativeMethods.acacia_mesh_renderer_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteRendererData(FfiMeshRenderer data)
    {
        ThrowIfFailed(NativeMethods.acacia_mesh_renderer_set(Entity, (nint)(&data)));
    }

    private static void WriteMatrixFields(Matrix4x4 matrix, Span<float> destination)
    {
        destination[0] = matrix.M11;
        destination[1] = matrix.M12;
        destination[2] = matrix.M13;
        destination[3] = matrix.M14;
        destination[4] = matrix.M21;
        destination[5] = matrix.M22;
        destination[6] = matrix.M23;
        destination[7] = matrix.M24;
        destination[8] = matrix.M31;
        destination[9] = matrix.M32;
        destination[10] = matrix.M33;
        destination[11] = matrix.M34;
        destination[12] = matrix.M41;
        destination[13] = matrix.M42;
        destination[14] = matrix.M43;
        destination[15] = matrix.M44;
    }

    private static FfiSkinInfluence ToFfi(SkinInfluence influence) =>
        new() { Joint = influence.Joint, Weight = influence.Weight };

    internal static byte[] EncodeBlendShapeName(string name)
    {
        return RuntimeReferenceGuards.GetUtf8Bytes(name, nameof(name));
    }

    internal static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(
                NativeErrors.Describe("Native SkinnedMeshRenderer call failed", status)
            );
    }

    private static bool ReadBoolByte(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    $"Native SkinnedMeshRenderer {propertyName} read returned invalid bool byte",
                    StatusCode.InternalError
                )
            ),
        };

    private static void RequireFinite(Matrix4x4 matrix, string name)
    {
        ReadOnlySpan<float> values =
        [
            matrix.M11,
            matrix.M12,
            matrix.M13,
            matrix.M14,
            matrix.M21,
            matrix.M22,
            matrix.M23,
            matrix.M24,
            matrix.M31,
            matrix.M32,
            matrix.M33,
            matrix.M34,
            matrix.M41,
            matrix.M42,
            matrix.M43,
            matrix.M44,
        ];
        for (int i = 0; i < values.Length; i++)
        {
            if (!float.IsFinite(values[i]))
                throw new ArgumentOutOfRangeException(name, matrix, $"{name} must contain only finite values.");
        }
    }

    private static void RequireSkinInfluence(SkinInfluence influence, string name)
    {
        RuntimeReferenceGuards.RequireUnitInterval(influence.Weight, $"{name}.{nameof(SkinInfluence.Weight)}");
    }
}
