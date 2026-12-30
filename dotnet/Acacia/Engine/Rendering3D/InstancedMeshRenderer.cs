#nullable enable

using System.Numerics;
using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

/// <summary>
/// Draws up to 1,000,000 copies of one mesh and material from a single node through the
/// GPU instanced batch pipeline.
/// </summary>
public sealed partial class InstancedMeshRenderer : Renderer3D
{
    internal const int MaxInstanceCount = 1_000_000;

    internal InstancedMeshRenderer(Entity entity)
        : base(entity) { }

    /// <summary>The mesh drawn for every instance: an imported mesh asset or a <see cref="RuntimeMesh"/>.</summary>
    public MeshRef Mesh
    {
        get => MeshRef.FromFfi(ReadData().Mesh);
        set
        {
            FfiInstancedMeshRenderer data = ReadData();
            data.Mesh = value.ToFfi();
            WriteData(data);
        }
    }

    /// <summary>The material drawn for every instance.</summary>
    public AssetRef<MaterialAsset> Material
    {
        get
        {
            Guid uuid = ReadData().Material.ToGuid();
            return uuid == Guid.Empty ? AssetRef<MaterialAsset>.Empty : AssetRef<MaterialAsset>.From(uuid);
        }
        set
        {
            if (value.IsEmpty)
                throw new InstancedMeshException(
                    InstancedMeshError.EmptyMaterial,
                    "InstancedMeshRenderer.Material must not be empty."
                );

            FfiInstancedMeshRenderer data = ReadData();
            data.Material = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    /// <summary>
    /// How this instanced batch participates in shadow-map and scene passes.
    /// <see cref="Rendering3D.ShadowCastingMode.On"/> uses front-face culling; use
    /// <see cref="Rendering3D.ShadowCastingMode.TwoSided"/> for single-sided shadow casters.
    /// </summary>
    public ShadowCastingMode ShadowCastingMode
    {
        get => ReadData().ShadowCastingMode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiInstancedMeshRenderer data = ReadData();
            data.ShadowCastingMode = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Whether this instanced batch receives direct shadow maps and screen-space contact shadows.
    /// Cloud shadows, baked lightmaps, reflection and light probes, and ambient light are unaffected.
    /// </summary>
    public bool ReceiveShadows
    {
        get => ReadBoolByte(ReadData().ReceiveShadows, nameof(ReceiveShadows));
        set
        {
            FfiInstancedMeshRenderer data = ReadData();
            data.ReceiveShadows = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>The sort layer the batch draws in: a lower layer draws first.</summary>
    public SortLayer SortLayer
    {
        get => new(ReadData().SortLayer);
        set
        {
            FfiInstancedMeshRenderer data = ReadData();
            data.SortLayer = value.Index;
            WriteData(data);
        }
    }

    /// <summary>Where the batch draws within its <see cref="SortLayer"/>: a lower order draws first.</summary>
    public SortOrder SortOrder
    {
        get => new(ReadData().SortOrder);
        set
        {
            FfiInstancedMeshRenderer data = ReadData();
            data.SortOrder = value.Value;
            WriteData(data);
        }
    }

    /// <summary>Coordinate space of the per-instance transform matrices.</summary>
    public InstanceSpace Space
    {
        get => ReadData().Space;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiInstancedMeshRenderer data = ReadData();
            data.Space = value;
            WriteData(data);
        }
    }

    /// <summary>Total allocated instance slots on this renderer.</summary>
    public int InstanceCount
    {
        get
        {
            unsafe
            {
                uint count;
                InstancedMeshException.ThrowIfFailed(
                    NativeMethods.acacia_instanced_mesh_renderer_get_instance_count(Entity, (nint)(&count)),
                    "failed to read InstancedMeshRenderer instance count"
                );
                return checked((int)count);
            }
        }
    }

    /// <summary>Number of leading instances (<c>0..=InstanceCount</c>) currently drawn.</summary>
    public int VisibleCount
    {
        get
        {
            unsafe
            {
                uint count;
                InstancedMeshException.ThrowIfFailed(
                    NativeMethods.acacia_instanced_mesh_renderer_get_visible_count(Entity, (nint)(&count)),
                    "failed to read InstancedMeshRenderer visible count"
                );
                return checked((int)count);
            }
        }
        set
        {
            if (value < 0)
                throw new ArgumentOutOfRangeException(nameof(value), value, "VisibleCount cannot be negative.");

            InstancedMeshException.ThrowIfFailed(
                NativeMethods.acacia_instanced_mesh_renderer_set_visible_count(Entity, (uint)value),
                "failed to write InstancedMeshRenderer visible count"
            );
        }
    }

    /// <summary>
    /// Replace all instance transforms and reset <see cref="VisibleCount"/> to <paramref name="transforms"/>.Length.
    /// Up to 1,000,000 instances are accepted, though a GPU device with a smaller storage buffer binding limit may
    /// hold fewer; a batch that exceeds the device limit is skipped with an error log while the rest of the scene
    /// continues drawing.
    /// </summary>
    public unsafe void SetTransforms(ReadOnlySpan<Matrix4x4> transforms)
    {
        if (transforms.Length > MaxInstanceCount)
            throw new InstancedMeshException(
                InstancedMeshError.InstanceLimitExceeded,
                $"Instance count {transforms.Length} exceeds the limit of {MaxInstanceCount}."
            );

        for (int i = 0; i < transforms.Length; i++)
        {
            if (!IsFinite(transforms[i]))
                throw new InstancedMeshException(
                    InstancedMeshError.NonFiniteTransform,
                    $"Instance transform at index {i} contains a NaN or infinite component."
                );
        }

        if (transforms.IsEmpty)
        {
            InstancedMeshException.ThrowIfFailed(
                NativeMethods.acacia_instanced_mesh_renderer_set_transforms(Entity, nint.Zero, 0),
                "failed to write InstancedMeshRenderer transforms"
            );
            return;
        }

        fixed (Matrix4x4* ptr = transforms)
        {
            InstancedMeshException.ThrowIfFailed(
                NativeMethods.acacia_instanced_mesh_renderer_set_transforms(
                    Entity,
                    (nint)ptr,
                    checked((uint)transforms.Length)
                ),
                "failed to write InstancedMeshRenderer transforms"
            );
        }
    }

    /// <summary>Overwrite a contiguous slice of instance transforms starting at <paramref name="start"/>.</summary>
    public unsafe void SetTransformsRange(int start, ReadOnlySpan<Matrix4x4> transforms)
    {
        if (start < 0)
            throw new ArgumentOutOfRangeException(nameof(start), start, "Start index cannot be negative.");

        if (transforms.IsEmpty)
        {
            InstancedMeshException.ThrowIfFailed(
                NativeMethods.acacia_instanced_mesh_renderer_set_transforms_range(Entity, (uint)start, nint.Zero, 0),
                "failed to write InstancedMeshRenderer transform range"
            );
            return;
        }

        fixed (Matrix4x4* ptr = transforms)
        {
            InstancedMeshException.ThrowIfFailed(
                NativeMethods.acacia_instanced_mesh_renderer_set_transforms_range(
                    Entity,
                    (uint)start,
                    (nint)ptr,
                    checked((uint)transforms.Length)
                ),
                "failed to write InstancedMeshRenderer transform range"
            );
        }
    }

    /// <summary>Overwrite one instance transform at <paramref name="index"/>.</summary>
    public unsafe void SetTransform(int index, Matrix4x4 transform)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Instance index cannot be negative.");

        Matrix4x4 copy = transform;
        InstancedMeshException.ThrowIfFailed(
            NativeMethods.acacia_instanced_mesh_renderer_set_transform(Entity, (uint)index, (nint)(&copy)),
            "failed to write InstancedMeshRenderer transform"
        );
    }

    /// <summary>Read one stored instance transform at <paramref name="index"/>.</summary>
    public unsafe Matrix4x4 GetTransform(int index)
    {
        if (index < 0)
            throw new ArgumentOutOfRangeException(nameof(index), index, "Instance index cannot be negative.");

        Matrix4x4 result;
        InstancedMeshException.ThrowIfFailed(
            NativeMethods.acacia_instanced_mesh_renderer_get_transform(Entity, (uint)index, (nint)(&result)),
            "failed to read InstancedMeshRenderer transform"
        );
        return result;
    }

    /// <summary>Remove all instances and reset <see cref="VisibleCount"/> to zero.</summary>
    public void Clear()
    {
        InstancedMeshException.ThrowIfFailed(
            NativeMethods.acacia_instanced_mesh_renderer_clear(Entity),
            "failed to clear InstancedMeshRenderer"
        );
    }

    private unsafe FfiInstancedMeshRenderer ReadData()
    {
        FfiInstancedMeshRenderer data;
        InstancedMeshException.ThrowIfFailed(
            NativeMethods.acacia_instanced_mesh_renderer_get(Entity, (nint)(&data)),
            "failed to read InstancedMeshRenderer"
        );
        return data;
    }

    private unsafe void WriteData(FfiInstancedMeshRenderer data)
    {
        InstancedMeshException.ThrowIfFailed(
            NativeMethods.acacia_instanced_mesh_renderer_set(Entity, (nint)(&data)),
            "failed to write InstancedMeshRenderer"
        );
    }

    private static bool IsFinite(in Matrix4x4 m) =>
        float.IsFinite(m.M11)
        && float.IsFinite(m.M12)
        && float.IsFinite(m.M13)
        && float.IsFinite(m.M14)
        && float.IsFinite(m.M21)
        && float.IsFinite(m.M22)
        && float.IsFinite(m.M23)
        && float.IsFinite(m.M24)
        && float.IsFinite(m.M31)
        && float.IsFinite(m.M32)
        && float.IsFinite(m.M33)
        && float.IsFinite(m.M34)
        && float.IsFinite(m.M41)
        && float.IsFinite(m.M42)
        && float.IsFinite(m.M43)
        && float.IsFinite(m.M44);

    private static bool ReadBoolByte(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    $"Native InstancedMeshRenderer {propertyName} read returned invalid bool byte",
                    StatusCode.InternalError
                )
            ),
        };
}
