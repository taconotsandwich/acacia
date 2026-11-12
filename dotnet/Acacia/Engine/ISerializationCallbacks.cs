namespace Acacia.Engine;

/// <summary>
/// Hooks the generated tree codecs call on a <c>[Serializable]</c> type or data asset.
/// <see cref="OnBeforeSave"/> runs before the fields are written; <see cref="OnAfterLoad"/>
/// runs after the stored fields are filled.
/// </summary>
public interface ISerializationCallbacks
{
    void OnBeforeSave()
    {
    }

    void OnAfterLoad()
    {
    }
}
