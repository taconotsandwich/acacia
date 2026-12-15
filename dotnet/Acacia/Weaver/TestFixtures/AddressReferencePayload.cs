using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class AddressReferencePayload : IReferencePayload
{
    [Reference]
    public IReferencePayload[]? Links = new IReferencePayload[1];

    public ref IReferencePayload ElementReference() => ref Links![0];
}
