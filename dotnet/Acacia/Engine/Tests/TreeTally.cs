namespace Acacia.Engine.Tests;

/// <summary>A struct whose callbacks change the value the codec writes and reads.</summary>
[Serializable]
public struct TreeTally : ISerializationCallbacks
{
    public int count;

    [NonSerialized]
    public bool loaded;

    public void OnBeforeSave() => count = Math.Max(count, 1);

    public void OnAfterLoad() => loaded = true;
}
