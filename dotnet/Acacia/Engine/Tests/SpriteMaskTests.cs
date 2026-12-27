using Acacia.Editor.Testing;
using Acacia.Engine.Rendering;
using Acacia.Engine.Rendering2D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

[Collection(ScriptPacketDataPlaneCollection.Name)]
public sealed class SpriteMaskTests
{
    [Fact]
    public void EnumAndErrorOrdinalsMatchNativeContract()
    {
        Assert.Equal(
            new byte[] { 0, 1, 2 },
            new[]
            {
                SpriteMaskInteraction.None,
                SpriteMaskInteraction.VisibleInsideMask,
                SpriteMaskInteraction.VisibleOutsideMask,
            }.Select(value => (byte)value)
        );
        Assert.Equal((byte)0, (byte)SpriteMaskError.AlphaCutoffOutOfRange);
    }

    [Fact]
    public void SortingGroupSpriteMaskAndMaskInteractionRoundTripThroughNative()
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "rendering2d.sprite_mask",
                "acacia_script_harness_install",
                "acacia_script_harness_uninstall",
                "acacia_script_harness_add_component",
                "acacia_node_create_with_dimension",
                "acacia_component_exists",
                "acacia_component_get_enabled",
                "acacia_component_set_enabled",
                "acacia_sorting_group_get_sort_layer",
                "acacia_sorting_group_set_sort_layer",
                "acacia_sorting_group_get_sort_order",
                "acacia_sorting_group_set_sort_order",
                "acacia_sprite_mask_get_sprite",
                "acacia_sprite_mask_set_sprite",
                "acacia_sprite_mask_get_alpha_cutoff",
                "acacia_sprite_mask_set_alpha_cutoff",
                "acacia_sprite_mask_get_is_custom_range_active",
                "acacia_sprite_mask_set_is_custom_range_active",
                "acacia_sprite_mask_get_front_sort_layer",
                "acacia_sprite_mask_set_front_sort_layer",
                "acacia_sprite_mask_get_front_sort_order",
                "acacia_sprite_mask_set_front_sort_order",
                "acacia_sprite_mask_get_back_sort_layer",
                "acacia_sprite_mask_set_back_sort_layer",
                "acacia_sprite_mask_get_back_sort_order",
                "acacia_sprite_mask_set_back_sort_order",
                "acacia_sprite_mask_last_error",
                "acacia_sprite_renderer_get_mask_interaction",
                "acacia_sprite_renderer_set_mask_interaction",
                "acacia_sprite_renderer_get_material",
                "acacia_sprite_renderer_set_material",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);

        // SortingGroup properties and enablement.
        Assert.False(node.TryGet<SortingGroup>(out _));
        SortingGroup group = harness.AddComponent<SortingGroup>(node);
        Assert.Same(group, node.Require<SortingGroup>());
        Assert.True(group.Enabled);
        Assert.Equal(new SortLayer(0), group.SortLayer);
        Assert.Equal(new SortOrder(0), group.SortOrder);

        group.SortLayer = new SortLayer(4);
        group.SortOrder = new SortOrder(-15);
        group.Enabled = false;
        Assert.Equal(new SortLayer(4), group.SortLayer);
        Assert.Equal(new SortOrder(-15), group.SortOrder);
        Assert.False(group.Enabled);

        // SpriteMask defaults, properties, validation exception, enablement, and empty clearing.
        Assert.False(node.TryGet<SpriteMask>(out _));
        AssetRef<SpriteAsset> spriteA = AssetRef<SpriteAsset>.From(Guid.NewGuid());
        AssetRef<SpriteAsset> spriteB = AssetRef<SpriteAsset>.From(Guid.NewGuid());

        SpriteMask mask = harness.AddComponent<SpriteMask>(node);
        Assert.Same(mask, node.Require<SpriteMask>());
        Assert.True(mask.Enabled);
        Assert.Equal(AssetRef<SpriteAsset>.Empty, mask.Sprite);
        Assert.Equal(0.5f, mask.AlphaCutoff);
        Assert.False(mask.IsCustomRangeActive);
        Assert.Equal(new SortLayer(0), mask.FrontSortLayer);
        Assert.Equal(new SortOrder(0), mask.FrontSortOrder);
        Assert.Equal(new SortLayer(0), mask.BackSortLayer);
        Assert.Equal(new SortOrder(0), mask.BackSortOrder);

        mask.Sprite = spriteA;
        Assert.Equal(spriteA, mask.Sprite);
        mask.Sprite = spriteB;
        mask.AlphaCutoff = 0.25f;
        mask.IsCustomRangeActive = true;
        mask.FrontSortLayer = new SortLayer(3);
        mask.FrontSortOrder = new SortOrder(12);
        mask.BackSortLayer = new SortLayer(1);
        mask.BackSortOrder = new SortOrder(-4);
        mask.Enabled = false;

        Assert.Equal(spriteB, mask.Sprite);
        Assert.Equal(0.25f, mask.AlphaCutoff);
        Assert.True(mask.IsCustomRangeActive);
        Assert.Equal(new SortLayer(3), mask.FrontSortLayer);
        Assert.Equal(new SortOrder(12), mask.FrontSortOrder);
        Assert.Equal(new SortLayer(1), mask.BackSortLayer);
        Assert.Equal(new SortOrder(-4), mask.BackSortOrder);
        Assert.False(mask.Enabled);

        mask.Sprite = AssetRef<SpriteAsset>.Empty;
        Assert.Equal(AssetRef<SpriteAsset>.Empty, mask.Sprite);

        foreach (float invalid in new[] { -0.1f, 1.1f, float.NaN, float.PositiveInfinity })
        {
            SpriteMaskException ex = Assert.Throws<SpriteMaskException>(() => mask.AlphaCutoff = invalid);
            Assert.Equal(SpriteMaskError.AlphaCutoffOutOfRange, ex.Error);
        }
        Assert.Equal(0.25f, mask.AlphaCutoff);

        // SpriteRenderer.MaskInteraction and Material round-trip.
        SpriteRenderer renderer = harness.AddComponent<SpriteRenderer>(node);
        Assert.Equal(SpriteMaskInteraction.None, renderer.MaskInteraction);
        renderer.MaskInteraction = SpriteMaskInteraction.VisibleInsideMask;
        Assert.Equal(SpriteMaskInteraction.VisibleInsideMask, renderer.MaskInteraction);
        renderer.MaskInteraction = SpriteMaskInteraction.VisibleOutsideMask;
        Assert.Equal(SpriteMaskInteraction.VisibleOutsideMask, renderer.MaskInteraction);

        AssetRef<MaterialInstanceAsset> matA = AssetRef<MaterialInstanceAsset>.From(Guid.NewGuid());
        AssetRef<MaterialInstanceAsset> matB = AssetRef<MaterialInstanceAsset>.From(Guid.NewGuid());
        Assert.Equal(AssetRef<MaterialInstanceAsset>.Empty, renderer.Material);
        renderer.Material = matA;
        Assert.Equal(matA, renderer.Material);
        renderer.Material = matB;
        Assert.Equal(matB, renderer.Material);
        renderer.Material = AssetRef<MaterialInstanceAsset>.Empty;
        Assert.Equal(AssetRef<MaterialInstanceAsset>.Empty, renderer.Material);
    }
}
