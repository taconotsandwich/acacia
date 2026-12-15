using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

public class UIScreenStackTests
{
    [Fact]
    public void ScreenDescriptorUsesModalCancelPopsDefaults()
    {
        var canvas = new EntityRef(new Entity { Bits = 0x0000000100000002UL });
        var desc = new UIScreenDescriptor(canvas);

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
        Assert.Throws<ArgumentNullException>(() => UIScreenStack.PushScreen(null!));
        Assert.Throws<ArgumentNullException>(() => UIScreenStack.ReplaceScreen(null!));

        var deadDesc = new UIScreenDescriptor(default);
        Assert.Throws<InvalidEntityException>(() => UIScreenStack.PushScreen(deadDesc));
        Assert.Throws<InvalidEntityException>(() => UIScreenStack.ReplaceScreen(deadDesc));
    }
}
