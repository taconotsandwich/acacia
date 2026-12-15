using Acacia.Engine.Serialization;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class ConcreteInheritedReferenceDerived : ConcreteInheritedReferenceBase
{
    public long DerivedCount = 13;
}
