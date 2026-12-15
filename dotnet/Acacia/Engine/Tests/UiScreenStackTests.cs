using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UiScreenStackTests
{
    [Fact]
    public void ScreenDescriptorUsesModalCancelPopsDefaults()
    {
        var canvas = new EntityRef(new Entity { Bits = 0x0000000100000002UL });
        var desc = new UiScreenDescriptor(canvas);

        Assert.Equal(canvas, desc.Canvas);
        Assert.True(desc.Modal);
        Assert.True(desc.CancelPops);
        Assert.False(desc.ManageVisibility);
        Assert.Equal(0, desc.Priority);
        Assert.Null(desc.ContextMap);
        Assert.Null(desc.Name);
    }

    [Fact]
    public void PushAndReplaceRejectDeadEntitiesBeforeNativeCall()
    {
        Assert.Throws<ArgumentNullException>(() => UiScreenStack.PushScreen(null!));
        Assert.Throws<ArgumentNullException>(() => UiScreenStack.ReplaceScreen(null!));

        var deadDesc = new UiScreenDescriptor(default);
        Assert.Throws<InvalidEntityException>(() => UiScreenStack.PushScreen(deadDesc));
        Assert.Throws<InvalidEntityException>(() => UiScreenStack.ReplaceScreen(deadDesc));
    }
}
