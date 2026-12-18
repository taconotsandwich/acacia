using System.Numerics;
using Acacia.Engine;
using Acacia.Engine.Mathematics;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;

namespace Acacia.Editor.Authoring;

public sealed partial class ToolDrawContext
{
    /// <summary>
    /// The imported mesh <paramref name="mesh"/>'s triangles placed by
    /// <paramref name="world"/>, filled with <paramref name="tint"/> and
    /// depth-tested against the 3D world.
    /// </summary>
    public void Mesh(AssetRef<MeshAsset> mesh, Matrix4x4 world, Color tint)
    {
        if (mesh.Id.IsEmpty)
        {
            throw new ArgumentException("Tool meshes must name a mesh asset.", nameof(mesh));
        }

        ReadOnlySpan<float> elements =
        [
            world.M11,
            world.M12,
            world.M13,
            world.M14,
            world.M21,
            world.M22,
            world.M23,
            world.M24,
            world.M31,
            world.M32,
            world.M33,
            world.M34,
            world.M41,
            world.M42,
            world.M43,
            world.M44,
        ];
        foreach (var element in elements)
        {
            if (!float.IsFinite(element))
            {
                throw new ArgumentException("Tool drawing coordinates and colors must be finite.", nameof(world));
            }
        }

        Begin("mesh");
        _writer.WriteString("mesh", mesh.Id.Value.ToString());
        _writer.WriteStartArray("world");
        foreach (var element in elements)
        {
            _writer.WriteNumberValue(element);
        }

        _writer.WriteEndArray();
        Write("tint", tint);
        _writer.WriteEndObject();
    }
}
