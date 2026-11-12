namespace Acacia.Engine;

/// <summary>
/// The version of a <c>[Serializable]</c> type's stored tree, at least 1. A type without the
/// attribute is version 1. Another version is stored in the type's table under
/// <c>$version</c>; a stored version newer than this one fails a strict read, and an older
/// one reaches <see cref="IUpgradable.Upgrade"/> when the type implements it.
/// </summary>
[AttributeUsage(AttributeTargets.Class | AttributeTargets.Struct, AllowMultiple = false, Inherited = false)]
public sealed class VersionAttribute(int version) : Attribute
{
    public int Version { get; } = version;
}
