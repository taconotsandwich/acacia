namespace Acacia.Engine.Tests;

/// <summary>
/// The same state after the rebuild: <c>Removed</c> is gone, <c>Retyped</c> became a string,
/// <c>Stamina</c> was renamed <c>Endurance</c>, <c>Sprint</c> was renamed <c>Dash</c> and
/// <c>Perk</c> no longer accepts the implementation the snapshot names.
/// </summary>
[Serializable]
public sealed class ReloadStateAfter
{
    public int Kept;
    public string Retyped = "initial";

    [FormerlyNamed("Stamina")]
    public int Endurance = 1;
    public ReloadGaitAfter Gait = ReloadGaitAfter.Dash;

    [Reference]
    public IReloadPerk? Perk = new ReloadKeptPerk();

    [Reference]
    public ITreeAbility? First;

    [Reference]
    public ITreeAbility? Second;
}
