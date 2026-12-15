namespace Acacia.Engine.Tests.Abilities;

/// <summary>A generic implementation: <c>IEffect&lt;Fire&gt;</c> closes it as <c>Burn&lt;Fire&gt;</c>.</summary>
[Serializable]
public sealed class Burn<T> : IEffect<T>
{
    public float dps;
}
