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

/// <summary>
/// A reference implementer that reads <see cref="ReferenceChainLink.Target"/> through
/// the element address of a woven array and through a woven aggregate field, inside
/// every branch shape the C# compiler emits for a condition.
/// </summary>
[Serializable]
public sealed class ReferenceChainNode : IReferencePayload
{
    public int Count = 3;

    public ReferenceChainLink[]? Chain = new ReferenceChainLink[1];

    public ReferenceChainLink Head;

    public int ReadCount() => Count;

    public void Link(int index, ReferenceChainNode? target) => Chain![index].Target = target;

    public void LinkHead(ReferenceChainNode? target) => Head.Target = target;

    public bool LinkedAnd(ReferenceChainNode child, bool first, bool second, bool last) =>
        first && second && Chain![0].Target == child && last;

    public bool LinkedOr(ReferenceChainNode child, bool first) =>
        first || Chain![0].Target == child;

    public int LinkedChoice(ReferenceChainNode child) =>
        Chain![0].Target == child ? 1 : 2;

    public int LinkedIf(ReferenceChainNode child)
    {
        if (Chain![0].Target != child)
        {
            return 0;
        }

        return 1;
    }

    public int LinkedCount() => Chain![0].Target?.Count ?? -1;

    public void BumpLinkedCount() => Chain![0].Target!.Count++;

    public bool HeadAnd(ReferenceChainNode child, bool first, bool last) =>
        first && Head.Target == child && last;
}

/// <summary>A script component holding the same reference-slot aggregate array.</summary>
public abstract class ReferenceChainScript : AcaciaScript
{
    public ReferenceChainLink[]? Links;

    public bool LinkedAnd(ReferenceChainNode child, bool first, bool second, bool last) =>
        first && second && Links![0].Target == child && last;
}
