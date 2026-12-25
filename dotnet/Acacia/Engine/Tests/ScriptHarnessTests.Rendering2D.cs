using Acacia.Editor.Testing;
using Acacia.Engine.Rendering2D;
using Acacia.Testing;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class ScriptHarnessTests
{
    [Fact]
    public void AddComponent_Adds_A_2D_Camera_And_A_Sprite_Whose_Fields_A_Script_Reads_And_Writes()
    {
        if (!AuthoringIsAvailable())
            return;
        using var harness = new ScriptHarness();
        Node node = World.CreateNode(NodeDimension.D2);

        Camera2D camera = harness.AddComponent<Camera2D>(node);
        SpriteRenderer sprite = harness.AddComponent<SpriteRenderer>(node);

        Assert.Equal((1f, 0), (camera.Zoom, camera.Priority));
        Assert.Equal((true, false, (short)0), (sprite.Visible, sprite.FlipX, sprite.SortOrder.Value));
        camera.Zoom = 2f;
        sprite.FlipX = true;
        Assert.Equal(2f, node.Require<Camera2D>().Zoom);
        Assert.True(node.Require<SpriteRenderer>().FlipX);
    }
}
