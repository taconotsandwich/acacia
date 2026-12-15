using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

/// <summary>
/// An aggregate whose only leaf is a <c>[Reference]</c> slot typed as a concrete
/// <c>[Serializable]</c> reference implementer, so reading the slot through an
/// element or field address yields a class value of a serializable type.
/// </summary>
[Serializable]
public struct ReferenceChainLink
{
    [Reference]
    public ReferenceChainNode? Target;
}
