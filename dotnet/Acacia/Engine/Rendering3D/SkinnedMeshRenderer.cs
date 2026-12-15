using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>Renders a skinned mesh with skeletal animation support.</summary>
public sealed partial class SkinnedMeshRenderer : Renderer3D
{
    internal SkinnedMeshRenderer(EntityRef entity)
        : base(entity) { }

    /// <summary>
    /// The material drawn by this skinned mesh renderer. Assign an authored material asset
    /// by reference (the engine loads it on demand), or a runtime-created material via
    /// <see cref="Material.ToAssetRef"/>. Material property mutation (e.g. tinting
    /// <see cref="Material.BaseColor"/>) is done on a <see cref="Material"/> object you
    /// created and hold; reading back a mutable <see cref="Material"/> from an
    /// authored-asset reference is intentionally not part of this surface.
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

    public GlobalIllumination GlobalIllumination
    {
        get => ReadRendererData().GlobalIllumination;
        set
        {
            if (value != GlobalIllumination.ProbeVolumes && value != GlobalIllumination.Lightmap)
                throw new ArgumentOutOfRangeException(nameof(value));
            FfiMeshRenderer data = ReadRendererData();
            data.GlobalIllumination = value;
            WriteRendererData(data);
        }
    }

    public float LightmapScale
    {
        get => ReadRendererData().LightmapScale;
        set
        {
            if (!float.IsFinite(value) || value <= 0)
                throw new ArgumentOutOfRangeException(nameof(value));
            FfiMeshRenderer data = ReadRendererData();
            data.LightmapScale = value;
            WriteRendererData(data);
        }
    }

    /// <summary>Coarse draw ordering layer. Higher layers render after lower layers.</summary>
    public byte SortingLayer
    {
        get => ReadRendererData().SortLayer;
        set
        {
            FfiMeshRenderer data = ReadRendererData();
            data.SortLayer = value;
            WriteRendererData(data);
        }
    }

    /// <summary>Draw ordering value within <see cref="SortingLayer"/>.</summary>
    public ushort SortingOrder
    {
        get => ReadRendererData().SortOrder;
        set
        {
            FfiMeshRenderer data = ReadRendererData();
            data.SortOrder = value;
            WriteRendererData(data);
        }
    }

    /// <summary>Whether this renderer participates in shadow-map passes.</summary>
    public bool CastsShadows
    {
        get => ReadBoolByte(ReadRendererData().CastsShadows, nameof(CastsShadows));
        set
        {
            FfiMeshRenderer data = ReadRendererData();
            data.CastsShadows = value ? (byte)1 : (byte)0;
            WriteRendererData(data);
        }
    }

    /// <summary>Number of skin matrices currently uploaded to this renderer.</summary>
    public uint SkinMatrixCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_skin_matrix_count(Entity.Inner, (nint)(&count))
                );
                return count;
            }
        }
    }

    /// <summary>Number of per-vertex skin influences currently uploaded to this renderer.</summary>
    public uint SkinInfluenceCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_skin_influence_count(Entity.Inner, (nint)(&count))
                );
                return count;
            }
        }
    }

    /// <summary>Number of blend shapes available on this renderer's mesh.</summary>
    public uint BlendShapeCount
    {
        get
        {
            unsafe
            {
                uint count;
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_count(Entity.Inner, (nint)(&count))
                );
                return count;
            }
        }
    }

    /// <summary>
    /// Load state of the morph target data backing this renderer's blend shapes.
    /// Weights may be written before the data loads; they are buffered and applied
    /// once the state reaches <see cref="AssetState.Loaded"/>.
    /// </summary>
    public AssetState State
    {
        get
        {
            unsafe
            {
                byte state;
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_state(Entity.Inner, (nint)(&state))
                );
                return (AssetState)state;
            }
        }
    }

    /// <summary>True once this renderer's morph target data has finished loading.</summary>
    public bool IsReady => State == AssetState.Loaded;

    /// <summary>Returns the blend shape name at the given index, or null when the index is out of range.</summary>
    public string? GetBlendShapeName(int index)
    {
        RequireBlendShapeIndex(index);
        int required = NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_name(
            Entity.Inner,
            checked((uint)index),
            nint.Zero,
            0
        );
        if (required == int.MinValue)
            throw new InvalidOperationException(
                NativeErrors.Describe(
                    "Native SkinnedMeshRenderer blend shape name read failed",
                    StatusCode.InternalError
                )
            );
        if (required == 0)
            return null;

        int length = required < 0 ? checked(-required) : required;
        byte[] bytes = new byte[length];
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                int written = NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_name(
                    Entity.Inner,
                    checked((uint)index),
                    (nint)ptr,
                    bytes.Length
                );
                if (written == int.MinValue)
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            "Native SkinnedMeshRenderer blend shape name read failed",
                            StatusCode.InternalError
                        )
                    );
                if (written != bytes.Length)
                    throw new InvalidOperationException(
                        NativeErrors.Describe(
                            "Native SkinnedMeshRenderer blend shape name buffer contract was violated",
                            StatusCode.InternalError
                        )
                    );
                return RuntimeReferenceGuards.GetUtf8String(bytes);
            }
        }
    }

    /// <summary>Finds a blend shape by name and returns -1 when it is not present.</summary>
    public int FindBlendShape(string name)
    {
        byte[] bytes = EncodeBlendShapeName(name);
        unsafe
        {
            int index;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_find_blend_shape(
                        Entity.Inner,
                        (nint)ptr,
                        bytes.Length,
                        (nint)(&index)
                    )
                );
            }
            return index;
        }
    }

    /// <summary>
    /// Sets a named blend shape weight. Acacia weights are normalized: 0 disables the target, 1 applies the full
    /// target.
    /// </summary>
    public void SetBlendShapeWeight(string name, float weight)
    {
        RuntimeReferenceGuards.RequireUnitInterval(weight, nameof(weight));
        byte[] bytes = EncodeBlendShapeName(name);
        unsafe
        {
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_set_blend_shape_weight(
                        Entity.Inner,
                        (nint)ptr,
                        bytes.Length,
                        weight
                    )
                );
            }
        }
    }

    /// <summary>Reads a named blend shape weight. Missing weights read back as 0.</summary>
    public float GetBlendShapeWeight(string name)
    {
        byte[] bytes = EncodeBlendShapeName(name);
        unsafe
        {
            float weight;
            fixed (byte* ptr = bytes)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_weight(
                        Entity.Inner,
                        (nint)ptr,
                        bytes.Length,
                        (nint)(&weight)
                    )
                );
            }
            return RuntimeReferenceGuards.RequireUnitInterval(weight, nameof(weight));
        }
    }

    /// <summary>Sets a blend shape weight by target index.</summary>
    public void SetBlendShapeWeight(int index, float weight)
    {
        RequireBlendShapeIndex(index);
        RuntimeReferenceGuards.RequireUnitInterval(weight, nameof(weight));
        ThrowIfFailed(
            NativeMethods.acacia_skinned_mesh_renderer_set_blend_shape_weight_index(
                Entity.Inner,
                checked((uint)index),
                weight
            )
        );
    }

    /// <summary>Reads a blend shape weight by target index.</summary>
    public float GetBlendShapeWeight(int index)
    {
        RequireBlendShapeIndex(index);
        unsafe
        {
            float weight;
            ThrowIfFailed(
                NativeMethods.acacia_skinned_mesh_renderer_get_blend_shape_weight_index(
                    Entity.Inner,
                    checked((uint)index),
                    (nint)(&weight)
                )
            );
            return RuntimeReferenceGuards.RequireUnitInterval(weight, nameof(weight));
        }
    }

    /// <summary>Clears all explicitly authored blend shape weights on this renderer.</summary>
    public void ClearBlendShapeWeights()
    {
        ThrowIfFailed(NativeMethods.acacia_skinned_mesh_renderer_clear_blend_shape_weights(Entity.Inner));
    }

    /// <summary>Upload bone matrices and matching per-vertex influences.</summary>
    public void SetSkinData(ReadOnlySpan<Matrix4x4> skinMatrices, ReadOnlySpan<SkinInfluence> influences)
    {
        SetSkinMatrices(skinMatrices);
        SetSkinInfluences(influences);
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
                ThrowIfFailed(NativeMethods.acacia_skinned_mesh_renderer_set_skin_matrices(Entity.Inner, nint.Zero, 0));
                return;
            }

            fixed (float* ptr = matrixData)
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_set_skin_matrices(
                        Entity.Inner,
                        (nint)ptr,
                        checked((uint)skinMatrices.Length)
                    )
                );
        }
    }

    /// <summary>Upload per-vertex joint indices and weights used to skin this renderer's mesh.</summary>
    public void SetSkinInfluences(ReadOnlySpan<SkinInfluence> influences)
    {
        FfiSkinInfluence[] ffiInfluences = new FfiSkinInfluence[influences.Length];
        for (int i = 0; i < influences.Length; i++)
        {
            RequireSkinInfluence(influences[i], $"influences[{i}]");
            ffiInfluences[i] = ToFfi(influences[i]);
        }

        unsafe
        {
            if (ffiInfluences.Length == 0)
            {
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_set_skin_influences(Entity.Inner, nint.Zero, 0)
                );
                return;
            }

            fixed (FfiSkinInfluence* ptr = ffiInfluences)
                ThrowIfFailed(
                    NativeMethods.acacia_skinned_mesh_renderer_set_skin_influences(
                        Entity.Inner,
                        (nint)ptr,
                        checked((uint)influences.Length)
                    )
                );
        }
    }

    private unsafe FfiMeshRenderer ReadRendererData()
    {
        FfiMeshRenderer data;
        ThrowIfFailed(NativeMethods.acacia_mesh_renderer_get(Entity.Inner, (nint)(&data)));
        return data;
    }

    private unsafe void WriteRendererData(FfiMeshRenderer data)
    {
        ThrowIfFailed(NativeMethods.acacia_mesh_renderer_set(Entity.Inner, (nint)(&data)));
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
        new()
        {
            Joint0 = influence.Joint0,
            Joint1 = influence.Joint1,
            Joint2 = influence.Joint2,
            Joint3 = influence.Joint3,
            Weight0 = influence.Weight0,
            Weight1 = influence.Weight1,
            Weight2 = influence.Weight2,
            Weight3 = influence.Weight3,
        };

    private static void RequireBlendShapeIndex(int index)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), "Blend shape index must be non-negative.");
    }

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
        RuntimeReferenceGuards.RequireUnitInterval(influence.Weight0, $"{name}.{nameof(SkinInfluence.Weight0)}");
        RuntimeReferenceGuards.RequireUnitInterval(influence.Weight1, $"{name}.{nameof(SkinInfluence.Weight1)}");
        RuntimeReferenceGuards.RequireUnitInterval(influence.Weight2, $"{name}.{nameof(SkinInfluence.Weight2)}");
        RuntimeReferenceGuards.RequireUnitInterval(influence.Weight3, $"{name}.{nameof(SkinInfluence.Weight3)}");
    }
}
