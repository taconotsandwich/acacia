using Acacia.Engine.Serialization;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class InheritedReferenceB : InheritedReferenceBase
{
    public long BCount = 7;
}
