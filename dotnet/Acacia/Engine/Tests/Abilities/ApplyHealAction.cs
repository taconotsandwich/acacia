namespace Acacia.Engine.Tests.Abilities;

/// <summary>Was <c>HealAction</c>: TOML that still names it so loads this one.</summary>
[Serializable, FormerlyNamed("Acacia.Engine.Tests.Abilities.HealAction")]
public sealed class ApplyHealAction : AbilityAction
{
    public float amount = 5f;
}
