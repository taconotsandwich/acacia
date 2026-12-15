namespace Acacia.Engine.Tests.Abilities;

[Serializable]
public sealed class ApplyDamageAction : AbilityAction
{
    public DamageType damageType;
    public ValueInput rawDamage = new();
}
