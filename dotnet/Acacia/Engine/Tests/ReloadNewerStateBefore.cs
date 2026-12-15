namespace Acacia.Engine.Tests;

/// <summary>Script state the snapshot stores at version 2.</summary>
[Serializable, Version(2)]
public sealed class ReloadNewerStateBefore
{
    public int Kept;
}
