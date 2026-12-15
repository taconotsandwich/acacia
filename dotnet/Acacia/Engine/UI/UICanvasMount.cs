namespace Acacia.Engine.UI;

/// <summary>
/// Where a <see cref="UICanvas"/> is drawn inside another: the host canvas's
/// entity, and the element of it whose content box the mounted canvas fills.
/// </summary>
public readonly record struct UICanvasMount(EntityRef Host, UIElementId Element);
