using System.ComponentModel;

namespace Acacia.Engine;

[EditorBrowsable(EditorBrowsableState.Never)]
public readonly struct ReferenceFactoryResult
{
    public ReferenceFactoryStatus Status { get; }
    public IAcaciaReferenceObject? Reference { get; }
    public bool Found => Status == ReferenceFactoryStatus.Created;

    private ReferenceFactoryResult(
        ReferenceFactoryStatus status,
        IAcaciaReferenceObject? reference)
    {
        Status = status;
        Reference = reference;
    }

    internal static ReferenceFactoryResult Created(IAcaciaReferenceObject reference) =>
        new(ReferenceFactoryStatus.Created, reference);

    internal static ReferenceFactoryResult Missing() =>
        new(ReferenceFactoryStatus.MissingFactory, null);
}
