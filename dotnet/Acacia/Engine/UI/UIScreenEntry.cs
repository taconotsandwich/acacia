namespace Acacia.Engine.UI;

/// <summary>
/// Summary of the topmost screen currently active on a window's <see cref="UIScreenStack"/>.
/// </summary>
public readonly record struct UIScreenEntry(ulong Id, EntityRef Canvas);
