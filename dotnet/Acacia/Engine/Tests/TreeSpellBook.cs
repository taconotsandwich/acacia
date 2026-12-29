namespace Acacia.Engine.Tests;

public sealed class TreeSpellBook : AcaciaDataAsset
{
    [Reference]
    public ITreeSpell? spell;

    [Reference]
    public ITreeSpell? backup;
}
