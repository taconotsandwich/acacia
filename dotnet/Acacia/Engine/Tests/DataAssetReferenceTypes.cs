namespace Acacia.Engine.Tests.Abilities;

// The plan's AbilityData example: a data asset whose [Reference] fields name their
// implementation with the TOML `type` key.

public sealed class AbilityData : AcaciaDataAsset
{
    public string abilityName = "";
    public Range<float> cooldown;
    [Reference] public List<AbilityAction> actions = new();
    [Reference] public List<IEffect<Fire>> onHit = new();
}

[Serializable]
public struct Range<T> where T : struct
{
    public T min;
    public T max;
}

public enum DamageType
{
    Physical,
    Poison,
}

public enum InputType
{
    Constant,
    EffectStacks,
}

public enum ComparisonOperator
{
    LessThan,
    GreaterThan,
}

[Serializable]
public sealed class ValueInput
{
    public InputType inputType;
    public float multiplier = 1f;
}

[Serializable]
public abstract class AbilityAction
{
}

[Serializable]
public sealed class ApplyDamageAction : AbilityAction
{
    public DamageType damageType;
    public ValueInput rawDamage = new();
}

[Serializable]
public sealed class CompareStatusAction : AbilityAction
{
    public ComparisonOperator op;
    [Reference] public AbilityAction? actionToExecute;
}

/// <summary>Was <c>HealAction</c>: TOML that still names it so loads this one.</summary>
[Serializable, FormerlyNamed("Acacia.Engine.Tests.Abilities.HealAction")]
public sealed class ApplyHealAction : AbilityAction
{
    public float amount = 5f;
}

/// <summary>An element an effect applies, closing <see cref="IEffect{TElement}"/>.</summary>
public sealed class Fire
{
}

public interface IEffect<TElement>
{
}

/// <summary>A generic implementation: <c>IEffect&lt;Fire&gt;</c> closes it as <c>Burn&lt;Fire&gt;</c>.</summary>
[Serializable]
public sealed class Burn<T> : IEffect<T>
{
    public float dps;
}
