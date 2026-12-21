namespace Acacia.Engine.UI;

/// <summary>Which DOM dispatch phase delivered a UI event.</summary>
public enum UIDispatchPhase : uint
{
    Capture = 0,
    Target = 1,
    Bubble = 2,
}
