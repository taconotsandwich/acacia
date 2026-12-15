using Acacia.Engine.Serialization;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public class ConcreteInheritedReferenceBase : IReferencePayload
{
    protected int SharedCount = 11;

    public int ReadSharedCount() => SharedCount;

    public void WriteSharedCount(int value) => SharedCount = value;
}
