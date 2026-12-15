namespace Acacia.Engine.Tests.Abilities;

[Serializable]
public sealed class CompareStatusAction : AbilityAction
{
    public ComparisonOperator op;

    [Reference]
    public AbilityAction? actionToExecute;
}
