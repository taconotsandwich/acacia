using Acacia.Engine.Serialization;

namespace Acacia.Engine.Tests;

/// <summary>Uses the default version and drops unknown keys.</summary>
[Serializable, IgnoreUnknownKeys]
public sealed class TreeLoose
{
    public int value = 7;
}
