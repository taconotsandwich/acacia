namespace Acacia.Editor.World;

public readonly record struct ReparentOptions(ReparentMode Mode, int? SiblingIndex = null);
