namespace Acacia.Engine.Tests;

/// <summary>Implements the callbacks interface without overriding either method.</summary>
[Serializable]
public sealed class TreeQuiet : ISerializationCallbacks
{
    public int value = 1;
}
