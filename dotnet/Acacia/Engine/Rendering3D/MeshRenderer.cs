using Acacia.Engine.Rendering;

namespace Acacia.Engine.Rendering3D;

public sealed partial class MeshRenderer : Renderer3D
{
    internal MeshRenderer(Entity entity)
        : base(entity) { }

    private MaterialOverrides? _materialOverrides;

    /// <summary>
    /// The material property values this renderer draws in place of its material's own. Made once
    /// per wrapper; every wrapper of one entity names the same set.
    /// </summary>
    [NoRustTwin("Rust passes the renderer entity to the MaterialOverrides functions")]
    public MaterialOverrides MaterialOverrides => _materialOverrides ??= new MaterialOverrides(Entity);

    /// <summary>
    /// The material drawn by this mesh renderer: an authored material asset, assigned by
    /// reference (the engine loads it on demand). The material is shared by every renderer
    /// that names it; set values on <see cref="MaterialOverrides"/> to change what this
    /// renderer alone draws.
    /// </summary>
    public AssetRef<MaterialAsset> Material
    {
        get => AssetRef<MaterialAsset>.From(ReadData().Material.ToGuid());
        set
        {
            RuntimeReferenceGuards.RequireAssetId(value.Id, nameof(value));
            FfiMeshRenderer data = ReadData();
            data.Material = FfiAssetRef.FromGuid(value.Id.Value);
            WriteData(data);
        }
    }

    public GlobalIllumination GlobalIllumination => ReadData().GlobalIllumination;

    public float LightmapScale => ReadData().LightmapScale;

    /// <summary>The sort layer the renderer draws in: a lower layer draws first.</summary>
    public SortLayer SortLayer
    {
        get => new(ReadData().SortLayer);
        set
        {
            FfiMeshRenderer data = ReadData();
            data.SortLayer = value.Index;
            WriteData(data);
        }
    }

    /// <summary>Where the renderer draws within its <see cref="SortLayer"/>: a lower order draws first.</summary>
    public SortOrder SortOrder
    {
        get => new(ReadData().SortOrder);
        set
        {
            FfiMeshRenderer data = ReadData();
            data.SortOrder = value.Value;
            WriteData(data);
        }
    }

    /// <summary>
    /// How this renderer participates in shadow-map and scene passes.
    /// <see cref="Rendering3D.ShadowCastingMode.On"/> uses front-face culling; use
    /// <see cref="Rendering3D.ShadowCastingMode.TwoSided"/> for single-sided shadow casters.
    /// </summary>
    public ShadowCastingMode ShadowCastingMode
    {
        get => ReadData().ShadowCastingMode;
        set
        {
            EnumGuards.ThrowIfUndefined(value, nameof(value));
            FfiMeshRenderer data = ReadData();
            data.ShadowCastingMode = value;
            WriteData(data);
        }
    }

    /// <summary>
    /// Whether this surface receives direct shadow maps and screen-space contact shadows.
    /// Cloud shadows, baked lightmaps, reflection and light probes, and ambient light are unaffected.
    /// </summary>
    public bool ReceiveShadows
    {
        get => ReadBoolByte(ReadData().ReceiveShadows, nameof(ReceiveShadows));
        set
        {
            FfiMeshRenderer data = ReadData();
            data.ReceiveShadows = value ? (byte)1 : (byte)0;
            WriteData(data);
        }
    }

    /// <summary>Add or replace the mesh renderer component on an entity.</summary>
    internal static MeshRenderer Add(
        Entity entity,
        AssetRef<MaterialAsset> material,
        SortLayer sortLayer = default,
        SortOrder sortOrder = default,
        ShadowCastingMode shadowCastingMode = ShadowCastingMode.On,
        bool receiveShadows = true
    )
    {
        RuntimeReferenceGuards.RequireAssetId(material.Id, nameof(material));
        EnumGuards.ThrowIfUndefined(shadowCastingMode, nameof(shadowCastingMode));

        var data = new FfiMeshRenderer
        {
            Material = FfiAssetRef.FromGuid(material.Id.Value),
            SortOrder = sortOrder.Value,
            SortLayer = sortLayer.Index,
            ShadowCastingMode = shadowCastingMode,
            ReceiveShadows = receiveShadows ? (byte)1 : (byte)0,
            GlobalIllumination = GlobalIllumination.ProbeVolumes,
            LightmapScale = 1.0f,
        };

        unsafe
        {
            ThrowIfFailed(NativeMethods.acacia_mesh_renderer_set(entity, (nint)(&data)));
        }
        return new MeshRenderer(entity);
    }

    private unsafe FfiMeshRenderer ReadData()
    {
        FfiMeshRenderer data;
        ThrowIfFailed(NativeMethods.acacia_mesh_renderer_get(Entity, (nint)(&data)));
        return data;
    }

    private unsafe void WriteData(FfiMeshRenderer data)
    {
        ThrowIfFailed(NativeMethods.acacia_mesh_renderer_set(Entity, (nint)(&data)));
    }

    private static void ThrowIfFailed(StatusCode status)
    {
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Native MeshRenderer call failed", status));
    }

    private static bool ReadBoolByte(byte value, string propertyName) =>
        value switch
        {
            0 => false,
            1 => true,
            _ => throw new InvalidOperationException(
                NativeErrors.Describe(
                    $"Native MeshRenderer {propertyName} read returned invalid bool byte",
                    StatusCode.InternalError
                )
            ),
        };
}
