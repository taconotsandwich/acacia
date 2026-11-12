namespace Acacia.Engine;

/// <summary>
/// A <c>[Serializable]</c> type that brings trees stored by earlier versions up to date. A read
/// fills the known fields, calls <see cref="Upgrade"/>, then
/// <see cref="ISerializationCallbacks.OnAfterLoad"/>. Unknown keys, and fields whose stored
/// enum name is not a member, are not errors: <see cref="Upgrade"/> sees them in
/// <see cref="StoredFields"/>, and they are dropped after it returns.
/// </summary>
public interface IUpgradable
{
    /// <summary>
    /// Runs after the known fields are filled, on every read. <paramref name="fromVersion"/> is the
    /// stored version (1 when none is stored); <paramref name="stored"/> holds every stored key.
    /// </summary>
    void Upgrade(int fromVersion, StoredFields stored);
}
