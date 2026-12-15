namespace Acacia.Engine.Tests;

/// <summary>Script state as the gameplay assembly declared it before a rebuild.</summary>
[Serializable]
public sealed class ReloadStateBefore
{
    public int Kept;
    public int Removed;
    public int Retyped;
    public int Stamina;
    public ReloadGaitBefore Gait;

    [Reference]
    public ITreeAbility? Perk;

    [Reference]
    public ITreeAbility? First;

    [Reference]
    public ITreeAbility? Second;
}
