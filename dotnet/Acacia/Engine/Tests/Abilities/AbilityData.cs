namespace Acacia.Engine.Tests.Abilities;

public sealed class AbilityData : AcaciaDataAsset
{
    public string abilityName = "";
    public Range<float> cooldown;

    [Reference]
    public List<AbilityAction> actions = new();

    [Reference]
    public List<IEffect<Fire>> onHit = new();
}
