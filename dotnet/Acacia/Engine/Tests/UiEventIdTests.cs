using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="UiEventIdExtensions"/> answers from the engine's event table,
/// as <c>UiEventId::bubbles</c> and <c>UiEventId::composed</c> do in Rust.
/// </summary>
public class UiEventIdTests
{
    [Theory]
    [InlineData(UiEventId.Click, UiEventPhase.End, true, true)]
    [InlineData(UiEventId.Hover, UiEventPhase.Start, false, false)]
    [InlineData(UiEventId.Hover, UiEventPhase.Update, true, true)]
    [InlineData(UiEventId.Focus, UiEventPhase.Start, false, true)]
    [InlineData(UiEventId.FocusIn, UiEventPhase.End, true, true)]
    [InlineData(UiEventId.Change, UiEventPhase.End, true, false)]
    [InlineData(UiEventId.Submit, UiEventPhase.End, true, false)]
    [InlineData(UiEventId.Submit, UiEventPhase.Cancel, false, false)]
    [InlineData(UiEventId.Reset, UiEventPhase.End, true, false)]
    [InlineData(UiEventId.Scroll, UiEventPhase.Update, false, false)]
    [InlineData(UiEventId.Mount, UiEventPhase.Start, false, false)]
    public void APublishedEventBubblesAndComposesAsItsDomEventDoes(
        UiEventId id, UiEventPhase phase, bool bubbles, bool composed)
    {
        Assert.Equal(bubbles, id.Bubbles(phase));
        Assert.Equal(composed, id.Composed(phase));
    }

    [Fact]
    public void APairTheUiNeverPublishesNeitherBubblesNorComposes()
    {
        int unpublished = 0;
        foreach (UiEventId id in Enum.GetValues<UiEventId>())
        {
            foreach (UiEventPhase phase in Enum.GetValues<UiEventPhase>())
            {
                if (UiAbi.TryEventPayload((uint)id, (uint)phase, out _))
                {
                    continue;
                }
                unpublished++;
                Assert.False(id.Bubbles(phase), $"{id} {phase}");
                Assert.False(id.Composed(phase), $"{id} {phase}");
            }
        }
        Assert.True(unpublished > 0);
        Assert.False(UiEventId.Click.Bubbles(UiEventPhase.Start));
    }
}
