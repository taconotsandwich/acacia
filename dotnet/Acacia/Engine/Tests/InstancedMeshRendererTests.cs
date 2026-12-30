#nullable enable

using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Editor.Testing;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering3D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class InstancedMeshRendererTests
{
    [Fact]
    public unsafe void EnumErrorOrdinalsAndMatrixLayoutMatchNativeContract()
    {
        Assert.Equal(new byte[] { 0, 1 }, new[] { InstanceSpace.Local, InstanceSpace.World }.Select(v => (byte)v));
        Assert.Equal(
            new byte[] { 0, 1, 2, 3 },
            new[]
            {
                ShadowCastingMode.Off,
                ShadowCastingMode.On,
                ShadowCastingMode.TwoSided,
                ShadowCastingMode.ShadowsOnly,
            }.Select(v => (byte)v)
        );
        Assert.Equal(
            new byte[] { 0, 1, 2, 3, 4, 5 },
            new[]
            {
                InstancedMeshError.NonFiniteTransform,
                InstancedMeshError.IndexOutOfBounds,
                InstancedMeshError.RangeOutOfBounds,
                InstancedMeshError.VisibleCountExceedsInstanceCount,
                InstancedMeshError.InstanceLimitExceeded,
                InstancedMeshError.EmptyMaterial,
            }.Select(v => (byte)v)
        );
        Assert.Equal(64, sizeof(Matrix4x4));

        Matrix4x4 sample = new(1f, 2f, 3f, 4f, 5f, 6f, 7f, 8f, 9f, 10f, 11f, 12f, 13f, 14f, 15f, 16f);
        ReadOnlySpan<float> floats = MemoryMarshal.Cast<Matrix4x4, float>(
            MemoryMarshal.CreateReadOnlySpan(ref sample, 1)
        );
        Assert.Equal([1f, 2f, 3f, 4f, 5f, 6f, 7f, 8f, 9f, 10f, 11f, 12f, 13f, 14f, 15f, 16f], floats.ToArray());
    }

    [Fact]
    public void ManagedValidationRejectsInvalidValuesBeforeNativeCalls()
    {
        var renderer = new InstancedMeshRenderer(new Entity(1));

        InstancedMeshException emptyMat = Assert.Throws<InstancedMeshException>(() =>
            renderer.Material = AssetRef<MaterialAsset>.Empty
        );
        Assert.Equal(InstancedMeshError.EmptyMaterial, emptyMat.Error);

        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.Space = (InstanceSpace)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.ShadowCastingMode = (ShadowCastingMode)255);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.VisibleCount = -1);
        Assert.Throws<ArgumentOutOfRangeException>(() => renderer.SetTransform(-1, Matrix4x4.Identity));
        Assert.Throws<ArgumentOutOfRangeException>(() => _ = renderer.GetTransform(-1));
        Assert.Throws<ArgumentOutOfRangeException>(() =>
            renderer.SetTransformsRange(-1, ReadOnlySpan<Matrix4x4>.Empty)
        );

        Matrix4x4 nanMatrix = Matrix4x4.Identity with { M41 = float.NaN };
        InstancedMeshException nonFinite = Assert.Throws<InstancedMeshException>(() =>
            renderer.SetTransforms([Matrix4x4.Identity, nanMatrix])
        );
        Assert.Equal(InstancedMeshError.NonFiniteTransform, nonFinite.Error);

        Matrix4x4 dummy = Matrix4x4.Identity;
        InstancedMeshException overLimit = Assert.Throws<InstancedMeshException>(() =>
        {
            ReadOnlySpan<Matrix4x4> oversized = MemoryMarshal.CreateReadOnlySpan(
                ref dummy,
                InstancedMeshRenderer.MaxInstanceCount + 1
            );
            renderer.SetTransforms(oversized);
        });
        Assert.Equal(InstancedMeshError.InstanceLimitExceeded, overLimit.Error);
    }

    [Fact]
    public void InstancedMeshRendererRoundTripsThroughNativeAndValidatesErrors()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering3d.instanced_mesh_renderer",
                "acacia_script_harness_install",
                "acacia_script_harness_uninstall",
                "acacia_script_harness_add_component",
                "acacia_node_create_with_dimension",
                "acacia_component_exists",
                "acacia_component_first",
                "acacia_component_get_enabled",
                "acacia_component_set_enabled",
                "acacia_runtime_mesh_create",
                "acacia_runtime_mesh_destroy",
                "acacia_instanced_mesh_renderer_get",
                "acacia_instanced_mesh_renderer_set",
                "acacia_instanced_mesh_renderer_set_transforms",
                "acacia_instanced_mesh_renderer_set_transforms_range",
                "acacia_instanced_mesh_renderer_set_transform",
                "acacia_instanced_mesh_renderer_get_transform",
                "acacia_instanced_mesh_renderer_get_instance_count",
                "acacia_instanced_mesh_renderer_get_visible_count",
                "acacia_instanced_mesh_renderer_set_visible_count",
                "acacia_instanced_mesh_renderer_clear",
                "acacia_instanced_mesh_renderer_last_error",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D3);

        Assert.False(node.TryGet<InstancedMeshRenderer>(out _));
        InstancedMeshRenderer renderer = harness.AddComponent<InstancedMeshRenderer>(node);
        Assert.Same(renderer, node.Require<InstancedMeshRenderer>());
        Assert.True(node.TryGet<Renderer3D>(out Renderer3D? asRenderer3D));
        Assert.Same(renderer, asRenderer3D);
        Assert.True(node.TryGet<Renderer>(out Renderer? asRenderer));
        Assert.Same(renderer, asRenderer);

        // Defaults.
        Assert.True(renderer.Enabled);
        Assert.Equal(MeshRef.Empty, renderer.Mesh);
        Assert.Equal(AssetRef<MaterialAsset>.Empty, renderer.Material);
        Assert.Equal(ShadowCastingMode.On, renderer.ShadowCastingMode);
        Assert.True(renderer.ReceiveShadows);
        Assert.Equal(new SortLayer(0), renderer.SortLayer);
        Assert.Equal(new SortOrder(0), renderer.SortOrder);
        Assert.Equal(InstanceSpace.Local, renderer.Space);
        Assert.Equal(0, renderer.InstanceCount);
        Assert.Equal(0, renderer.VisibleCount);

        // Authored fields can be configured before assigning Material.
        renderer.Space = InstanceSpace.World;
        renderer.SortLayer = new SortLayer(3);
        renderer.SortOrder = new SortOrder(-12);
        renderer.ShadowCastingMode = ShadowCastingMode.TwoSided;
        renderer.ReceiveShadows = false;
        Assert.Equal(InstanceSpace.World, renderer.Space);
        Assert.Equal(new SortLayer(3), renderer.SortLayer);
        Assert.Equal(new SortOrder(-12), renderer.SortOrder);
        Assert.Equal(ShadowCastingMode.TwoSided, renderer.ShadowCastingMode);
        Assert.False(renderer.ReceiveShadows);

        AssetRef<MaterialAsset> mat = AssetRef<MaterialAsset>.From(Guid.NewGuid());
        renderer.Material = mat;
        Assert.Equal(mat, renderer.Material);
        Assert.Equal(
            InstancedMeshError.EmptyMaterial,
            Assert.Throws<InstancedMeshException>(() => renderer.Material = AssetRef<MaterialAsset>.Empty).Error
        );
        Assert.Equal(mat, renderer.Material);

        // MeshRef supports both AssetRef<MeshAsset> and RuntimeMesh.
        AssetRef<MeshAsset> meshAsset = AssetRef<MeshAsset>.From(Guid.NewGuid());
        renderer.Mesh = meshAsset;
        Assert.Equal(MeshRef.From(meshAsset), renderer.Mesh);

        var meshData = new MeshData
        {
            Positions = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY },
            Indices = new uint[] { 0, 1, 2 },
        };
        using RuntimeMesh runtimeMesh = new(in meshData);
        renderer.Mesh = runtimeMesh;
        Assert.Equal(MeshRef.From(runtimeMesh), renderer.Mesh);
        Assert.Equal(MeshKind.Runtime, renderer.Mesh.Kind);

        // Non-symmetric transforms verify column/row layout fidelity across the FFI boundary.
        Matrix4x4 m0 =
            Matrix4x4.CreateScale(1.5f, 2.0f, 0.5f)
            * Matrix4x4.CreateRotationY(0.75f)
            * Matrix4x4.CreateTranslation(3.0f, -4.0f, 5.0f);
        Matrix4x4 m1 = Matrix4x4.CreateTranslation(-7.0f, 2.5f, 9.0f);
        Matrix4x4 m2 = Matrix4x4.CreateTranslation(11.0f, 0.0f, -6.0f);

        renderer.SetTransforms([m0, m1, m2]);
        Assert.Equal(3, renderer.InstanceCount);
        Assert.Equal(3, renderer.VisibleCount);
        Assert.Equal(m0, renderer.GetTransform(0));
        Assert.Equal(m1, renderer.GetTransform(1));
        Assert.Equal(m2, renderer.GetTransform(2));

        // Partial updates and VisibleCount pooling.
        Matrix4x4 m1Updated = Matrix4x4.CreateTranslation(10f, 20f, 30f);
        renderer.SetTransform(1, m1Updated);
        Assert.Equal(m1Updated, renderer.GetTransform(1));

        renderer.VisibleCount = 2;
        Assert.Equal(3, renderer.InstanceCount);
        Assert.Equal(2, renderer.VisibleCount);

        Matrix4x4 r1 = Matrix4x4.CreateTranslation(100f, 0f, 0f);
        Matrix4x4 r2 = Matrix4x4.CreateTranslation(200f, 0f, 0f);
        renderer.SetTransformsRange(1, [r1, r2]);
        Assert.Equal(m0, renderer.GetTransform(0));
        Assert.Equal(r1, renderer.GetTransform(1));
        Assert.Equal(r2, renderer.GetTransform(2));
        Assert.Equal(2, renderer.VisibleCount);

        // Native validation errors map to typed InstancedMeshException.Error variants.
        Assert.Equal(
            InstancedMeshError.IndexOutOfBounds,
            Assert.Throws<InstancedMeshException>(() => _ = renderer.GetTransform(3)).Error
        );
        Assert.Equal(
            InstancedMeshError.IndexOutOfBounds,
            Assert.Throws<InstancedMeshException>(() => renderer.SetTransform(3, Matrix4x4.Identity)).Error
        );
        Assert.Equal(
            InstancedMeshError.RangeOutOfBounds,
            Assert.Throws<InstancedMeshException>(() => renderer.SetTransformsRange(2, [m0, m1])).Error
        );
        Assert.Equal(
            InstancedMeshError.RangeOutOfBounds,
            Assert
                .Throws<InstancedMeshException>(() => renderer.SetTransformsRange(4, ReadOnlySpan<Matrix4x4>.Empty))
                .Error
        );
        Assert.Equal(
            InstancedMeshError.VisibleCountExceedsInstanceCount,
            Assert.Throws<InstancedMeshException>(() => renderer.VisibleCount = 4).Error
        );

        Matrix4x4 infMatrix = Matrix4x4.Identity with { M11 = float.PositiveInfinity };
        Assert.Equal(
            InstancedMeshError.NonFiniteTransform,
            Assert.Throws<InstancedMeshException>(() => renderer.SetTransform(0, infMatrix)).Error
        );
        Assert.Equal(
            InstancedMeshError.NonFiniteTransform,
            Assert.Throws<InstancedMeshException>(() => renderer.SetTransformsRange(1, [infMatrix])).Error
        );
        Assert.Equal(m0, renderer.GetTransform(0));
        Assert.Equal(r1, renderer.GetTransform(1));

        // Clear and enablement.
        renderer.Clear();
        Assert.Equal(0, renderer.InstanceCount);
        Assert.Equal(0, renderer.VisibleCount);
        Assert.Equal(mat, renderer.Material);

        renderer.Enabled = false;
        Assert.False(renderer.Enabled);
        renderer.Enabled = true;
        Assert.True(renderer.Enabled);
    }
}
