namespace Acacia.Engine.Tests;

/// <summary>Version 1 with <see cref="IUpgradable"/>, upgraded in place as a struct root.</summary>
[Serializable, Version(1)]
public struct TreeKeeper : IUpgradable
{
    public int kept;

    void IUpgradable.Upgrade(int fromVersion, StoredFields stored)
    {
        if (stored.TryGet("old", out int old))
            kept = old;
    }
}
