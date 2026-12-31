using Acacia.Editor.Testing;
using Acacia.Engine.Rendering3D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

// The script harness runs with no other test beside it.
[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class BlendShapesTests
{
    [Fact]
    public void ARefusedCallThrowsTheErrorAndTextARustScriptGets()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "blend shapes",
                "acacia_script_harness_install",
                "acacia_script_harness_add_component",
                "acacia_test_blend_shapes_attach",
                "acacia_skinned_mesh_renderer_get_blend_shape_count",
                "acacia_skinned_mesh_renderer_get_blend_shape_state",
                "acacia_skinned_mesh_renderer_get_blend_shape_name",
                "acacia_skinned_mesh_renderer_find_blend_shape",
                "acacia_skinned_mesh_renderer_set_blend_shape_weight",
                "acacia_skinned_mesh_renderer_get_blend_shape_weight",
                "acacia_skinned_mesh_renderer_set_blend_shape_weight_index",
                "acacia_skinned_mesh_renderer_get_blend_shape_weight_index",
                "acacia_skinned_mesh_renderer_clear_blend_shape_weights",
                "acacia_skinned_mesh_renderer_blend_shape_last_error"
            )
        )
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D3);
        BlendShapes shapes = harness.AddComponent<SkinnedMeshRenderer>(node).BlendShapes;

        Refuses(BlendShapeError.MissingTargets, "entity has no blend shape target data", () => _ = shapes.Count);
        Assert.False(shapes.IsReady);

        Assert.NotEqual(0, NativeTestFixtures.acacia_test_blend_shapes_attach(node.Entity.Bits));
        Assert.True(shapes.IsReady);
        Assert.Equal(AssetState.Loaded, shapes.State);
        Assert.Equal(2u, shapes.Count);
        Assert.Equal("Smile", shapes.Name(1));
        Assert.Null(shapes.Name(2));
        Assert.Equal(1u, shapes.Find("Smile"));
        Assert.Null(shapes.Find("Grin"));

        Refuses(BlendShapeError.UnknownShape, "mesh has no blend shape target of that name", () =>
            shapes.SetWeight("Grin", 0.5f)
        );
        Refuses(BlendShapeError.UnknownShape, "mesh has no blend shape target of that name", () =>
            _ = shapes.Weight("Grin")
        );
        Refuses(BlendShapeError.IndexOutOfRange, "blend shape index is out of range", () => shapes.SetWeight(2, 0.5f));
        Refuses(BlendShapeError.WeightOutOfRange, "blend shape weight must be finite and in [0, 1]", () =>
            shapes.SetWeight("Smile", 1.5f)
        );
        Refuses(BlendShapeError.WeightOutOfRange, "blend shape weight must be finite and in [0, 1]", () =>
            shapes.SetWeight(1, float.NaN)
        );

        shapes.SetWeight("Smile", 0.75f);
        Assert.Equal(0.75f, shapes.Weight("Smile"));
        Assert.Equal(0.75f, shapes.Weight(1));
        shapes.SetWeight(0, 0.25f);
        Assert.Equal(0.25f, shapes.Weight("Blink"));
        shapes.ClearWeights();
        Assert.Equal(0f, shapes.Weight("Smile"));
        Assert.Equal(0f, shapes.Weight(0));
    }

    private static void Refuses(BlendShapeError error, string text, Action call)
    {
        BlendShapeException refusal = Assert.Throws<BlendShapeException>(call);
        Assert.Equal(error, refusal.Error);
        Assert.Equal(text, refusal.Message);
    }
}
