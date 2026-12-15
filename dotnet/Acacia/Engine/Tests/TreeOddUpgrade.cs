namespace Acacia.Engine.Tests;

/// <summary>Asks for a type no tree field can hold.</summary>
[Serializable, Version(1)]
public sealed class TreeOddUpgrade : IUpgradable
{
    void IUpgradable.Upgrade(int fromVersion, StoredFields stored) => stored.TryGet("queue", out Queue<int>? _);
}
