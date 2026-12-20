using Acacia.Engine.UI;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// <see cref="UIEventIdExtensions"/> answers from the engine's event table,
/// as <c>UIEventId::bubbles</c>, <c>UIEventId::composed</c>,
/// <c>UIEventId::cancelable</c>, and <c>dom_event_name</c> do in Rust.
/// </summary>
public class UIEventIdTests
{
    [Fact]
    public void APublishedEventBubblesAndComposesAsItsDomEventDoes()
    {
        (UIEventId Id, UIEventPhase Phase, bool Bubbles, bool Composed)[] cases =
        [
            (UIEventId.Click, UIEventPhase.End, true, true),
            (UIEventId.Hover, UIEventPhase.Start, false, false),
            (UIEventId.Hover, UIEventPhase.Update, true, true),
            (UIEventId.Focus, UIEventPhase.Start, false, true),
            (UIEventId.FocusIn, UIEventPhase.End, true, true),
            (UIEventId.Change, UIEventPhase.End, true, false),
            (UIEventId.Submit, UIEventPhase.End, true, false),
            (UIEventId.Submit, UIEventPhase.Cancel, false, false),
            (UIEventId.Input, UIEventPhase.Cancel, true, false),
            (UIEventId.Reset, UIEventPhase.End, true, false),
            (UIEventId.Scroll, UIEventPhase.Update, false, false),
        ];

        foreach (var (id, phase, bubbles, composed) in cases)
        {
            Assert.Equal(bubbles, id.Bubbles(phase));
            Assert.Equal(composed, id.Composed(phase));
        }
    }

    [Fact]
    public void APublishedEventMapsToItsCanonicalDomEventName()
    {
        (UIEventId Id, UIEventPhase Phase, string Expected)[] cases =
        [
            (UIEventId.Click, UIEventPhase.End, "click"),
            (UIEventId.Hover, UIEventPhase.Start, "pointerenter"),
            (UIEventId.Hover, UIEventPhase.Update, "pointermove"),
            (UIEventId.Hover, UIEventPhase.End, "pointerleave"),
            (UIEventId.Press, UIEventPhase.Start, "pointerdown"),
            (UIEventId.Press, UIEventPhase.End, "pointerup"),
            (UIEventId.Press, UIEventPhase.Cancel, "pointercancel"),
            (UIEventId.Key, UIEventPhase.Start, "keydown"),
            (UIEventId.Key, UIEventPhase.End, "keyup"),
            (UIEventId.Input, UIEventPhase.End, "input"),
            (UIEventId.Change, UIEventPhase.End, "change"),
            (UIEventId.Focus, UIEventPhase.Start, "focus"),
            (UIEventId.Focus, UIEventPhase.End, "blur"),
            (UIEventId.Wheel, UIEventPhase.End, "wheel"),
            (UIEventId.Popup, UIEventPhase.Start, "toggle"),
            (UIEventId.Popup, UIEventPhase.End, "toggle"),
            (UIEventId.Command, UIEventPhase.End, "command"),
        ];

        foreach (var (id, phase, expected) in cases)
        {
            Assert.Equal(expected, id.EventName(phase));
        }
    }

    [Fact]
    public void AListenerCancelsOnlyWhatTheEngineHoldsForIt()
    {
        (UIEventId Id, UIEventPhase Phase, bool Cancelable)[] cases =
        [
            (UIEventId.Click, UIEventPhase.End, true),
            (UIEventId.Submit, UIEventPhase.End, true),
            (UIEventId.Submit, UIEventPhase.Cancel, false),
            (UIEventId.Reset, UIEventPhase.End, true),
            (UIEventId.Command, UIEventPhase.End, true),
            (UIEventId.Key, UIEventPhase.Start, true),
            (UIEventId.Key, UIEventPhase.End, true),
            (UIEventId.Key, UIEventPhase.Cancel, false),
            (UIEventId.Change, UIEventPhase.End, false),
            (UIEventId.ContextMenu, UIEventPhase.End, false),
        ];

        foreach (var (id, phase, cancelable) in cases)
        {
            Assert.Equal(cancelable, id.Cancelable(phase));
        }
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
                Assert.Equal(string.Empty, id.EventName(phase));
            }
        }
        Assert.True(unpublished > 0);
        Assert.False(UIEventId.Click.Bubbles(UIEventPhase.Start));
    }
}
