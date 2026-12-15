using Acacia.Editor.Authoring;
using Acacia.Engine.Mathematics;

namespace Acacia.Editor.Viewports;

/// <summary>Interaction state returned by <see cref="EditorHandles"/> methods.</summary>
public readonly record struct HandleInteraction(bool Active, bool Hot, HandleChange Change)
{
    public bool IsChanged => Change == HandleChange.Changed;
}
