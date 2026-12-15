using Acacia.Engine;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public abstract class InheritedReferenceBase : IReferencePayload
{
    protected int BaseCount = 3;

    protected string? BaseTitle = "base";

    [Reference]
    protected List<IReferencePayload>? BaseLinks = new();

    protected ReferenceHolder BaseHolder;

    public int ReadBaseCount() => BaseCount;

    public void WriteBaseCount(int value) => BaseCount = value;

    public string? ReadBaseTitle() => BaseTitle;

    public void WriteBaseTitle(string? value) => BaseTitle = value;

    public void AddBaseLink(IReferencePayload value) => BaseLinks!.Add(value);

    public int BaseLinkCount() => BaseLinks!.Count;

    public IReferencePayload ReadBaseLink(int index) => BaseLinks![index];

    public IReferencePayload? ReadBaseNested() => BaseHolder.Nested;

    public void WriteBaseNested(IReferencePayload? value) => BaseHolder.Nested = value;
}
