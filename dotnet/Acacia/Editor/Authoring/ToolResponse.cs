using Acacia.Engine;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Authoring;

/// <summary>What a tool did with an event.</summary>
public enum ToolResponse
{
    /// <summary>The editor handles the event as if no tool were active.</summary>
    Ignored,

    /// <summary>The tool used the event.</summary>
    Handled,

    /// <summary>The tool used the event and holds the pointer until the button is released.</summary>
    Captured,
}
