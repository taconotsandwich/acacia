using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

/// <summary>A script component holding the same reference-slot aggregate array.</summary>
public abstract class ReferenceChainScript : AcaciaScript
{
    public ReferenceChainLink[]? Links;

    public bool LinkedAnd(ReferenceChainNode child, bool first, bool second, bool last) =>
        first && second && Links![0].Target == child && last;
}
