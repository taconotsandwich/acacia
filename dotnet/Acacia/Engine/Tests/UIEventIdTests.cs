using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="UIEventIdExtensions"/> answers from the engine's event table,
/// as <c>UIEventId::bubbles</c>, <c>UIEventId::composed</c> and
/// <c>UIEventId::cancelable</c> do in Rust.
/// </summary>
public class UIEventIdTests
{
    [Theory]
    [InlineData(UIEventId.Click, UIEventPhase.End, true, true)]
    [InlineData(UIEventId.Hover, UIEventPhase.Start, false, false)]
    [InlineData(UIEventId.Hover, UIEventPhase.Update, true, true)]
    [InlineData(UIEventId.Focus, UIEventPhase.Start, false, true)]
    [InlineData(UIEventId.FocusIn, UIEventPhase.End, true, true)]
    [InlineData(UIEventId.Change, UIEventPhase.End, true, false)]
    [InlineData(UIEventId.Submit, UIEventPhase.End, true, false)]
    [InlineData(UIEventId.Submit, UIEventPhase.Cancel, false, false)]
    [InlineData(UIEventId.Input, UIEventPhase.Cancel, true, false)]
    [InlineData(UIEventId.Reset, UIEventPhase.End, true, false)]
    [InlineData(UIEventId.Scroll, UIEventPhase.Update, false, false)]
    [InlineData(UIEventId.Mount, UIEventPhase.Start, false, false)]
    public void APublishedEventBubblesAndComposesAsItsDomEventDoes(
        UIEventId id,
        UIEventPhase phase,
        bool bubbles,
        bool composed
    )
    {
        Assert.Equal(bubbles, id.Bubbles(phase));
        Assert.Equal(composed, id.Composed(phase));
    }

    [Theory]
    [InlineData(UIEventId.Click, UIEventPhase.End, true)]
    [InlineData(UIEventId.Submit, UIEventPhase.End, true)]
    [InlineData(UIEventId.Submit, UIEventPhase.Cancel, false)]
    [InlineData(UIEventId.Reset, UIEventPhase.End, true)]
    [InlineData(UIEventId.Command, UIEventPhase.End, true)]
    [InlineData(UIEventId.Key, UIEventPhase.Start, true)]
    [InlineData(UIEventId.Key, UIEventPhase.End, true)]
    [InlineData(UIEventId.Key, UIEventPhase.Cancel, false)]
    [InlineData(UIEventId.Change, UIEventPhase.End, false)]
    [InlineData(UIEventId.ContextMenu, UIEventPhase.End, false)]
    public void AListenerCancelsOnlyWhatTheEngineHoldsForIt(UIEventId id, UIEventPhase phase, bool cancelable)
    {
        Assert.Equal(cancelable, id.Cancelable(phase));
        var action = new UIActionEvent(
            1,
            2,
            0,
            default,
            id,
            phase,
            UIActionModifiers.None,
            new UIActionPayload.None(),
            "",
            null,
            null
        );
        Assert.Equal(cancelable, action.Cancelable);
    }

    [Fact]
    public void APairTheUINeverPublishesNeitherBubblesNorComposes()
    {
        int unpublished = 0;
        foreach (UIEventId id in Enum.GetValues<UIEventId>())
        {
            foreach (UIEventPhase phase in Enum.GetValues<UIEventPhase>())
            {
                if (UIAbi.TryEventPayload((uint)id, (uint)phase, out _))
                {
                    continue;
                }
                unpublished++;
                Assert.False(id.Bubbles(phase), $"{id} {phase}");
                Assert.False(id.Composed(phase), $"{id} {phase}");
                Assert.False(id.Cancelable(phase), $"{id} {phase}");
            }
        }
        Assert.True(unpublished > 0);
        Assert.False(UIEventId.Click.Bubbles(UIEventPhase.Start));
    }
}
