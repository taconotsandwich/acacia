namespace Acacia.Engine.Tests;

/// <summary>Version 2 without <see cref="IUpgradable"/>: an older tree keeps the initializers.</summary>
[Serializable, Version(2)]
public struct TreeStat
{
    public int value;
    public int bonus;
}
