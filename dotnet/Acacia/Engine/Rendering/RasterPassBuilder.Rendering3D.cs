#nullable enable
using Acacia.Engine.Rendering3D;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.Rendering;

public sealed partial class RasterPassBuilder
{
    /// <summary>Record a single mesh draw, which needs a mesh and a material.</summary>
    public unsafe void DrawMesh(DrawMeshDesc desc)
    {
        EnumGuards.ThrowIfUndefined(desc.Topology, nameof(desc));
        ArgumentOutOfRangeException.ThrowIfNegative(desc.SubmeshIndex, nameof(desc));
        ArgumentOutOfRangeException.ThrowIfNegative(desc.PassIndex, nameof(desc));
        if (desc.Mesh.IsEmpty || desc.Material.IsEmpty)
            throw new RenderGraphException(RenderGraphError.InvalidHandle, "DrawMesh needs a mesh and a material.");
        if (desc.InstanceCount <= 0)
            throw new RenderGraphException(
                RenderGraphError.InvalidInstanceCount,
                "DrawMesh instance count must be at least 1."
            );
        if (_mock is not null)
        {
            _mock.Record("draw_mesh", desc);
            return;
        }
        FfiMeshRef mesh = desc.Mesh.ToFfi();
        byte* material = stackalloc byte[16];
        UuidConvert.ToBigEndian(desc.Material.Id.Value, new Span<byte>(material, 16));
        float* transform = stackalloc float[16];
        RenderGraph.WriteMatrix(desc.Transform, new Span<float>(transform, 16));
        RenderGraph.ThrowIfFailed(
            NativeMethods.acacia_raster_pass_draw_mesh(
                mesh.Kind,
                mesh.Handle,
                (nint)mesh.AssetId,
                (nint)material,
                (nint)transform,
                (uint)desc.SubmeshIndex,
                (uint)desc.PassIndex,
                (uint)desc.InstanceCount,
                (byte)desc.Topology
            ),
            "Failed to record mesh draw"
        );
    }
}
