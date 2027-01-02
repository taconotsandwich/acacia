using System.Runtime.CompilerServices;
using Acacia.Engine.CompilerServices;

namespace Acacia.Engine.Serialization;

internal readonly struct ScriptReferenceCanonicalIdentity : IEquatable<ScriptReferenceCanonicalIdentity>
{
    private readonly IAcaciaReferenceObject? _detached;
    private readonly ReferenceAttachment _attachment;
    private readonly byte _kind;

    private ScriptReferenceCanonicalIdentity(
        IAcaciaReferenceObject? detached,
        ReferenceAttachment attachment,
        byte kind
    )
    {
        _detached = detached;
        _attachment = attachment;
        _kind = kind;
    }

    internal static ScriptReferenceCanonicalIdentity Create(object? value)
    {
        value = ScriptReferenceRuntime.StoredReferenceIdentity(value);
        if (value is null)
            return new ScriptReferenceCanonicalIdentity(null, default, kind: 0);
        if (value is not IAcaciaReferenceObject reference)
        {
            throw new InvalidOperationException(
                "A serialized reference value was not processed by the Acacia reference weaver."
            );
        }

        ReferenceAttachment attachment = reference.AcaciaReferenceAttachment;
        return attachment.State switch
        {
            ReferenceAttachmentState.Detached => new ScriptReferenceCanonicalIdentity(reference, attachment, kind: 1),
            ReferenceAttachmentState.Attached => new ScriptReferenceCanonicalIdentity(null, attachment, kind: 2),
            ReferenceAttachmentState.Collected => throw new InvalidOperationException(
                $"Collected RID {attachment.ReferenceId} cannot participate in a serialized reference aggregate hash "
                    + "role."
            ),
            _ => throw new InvalidOperationException($"Unknown reference attachment state {attachment.State}."),
        };
    }

    public bool Equals(ScriptReferenceCanonicalIdentity other)
    {
        if (_kind != other._kind)
            return false;
        return _kind switch
        {
            0 => true,
            1 => ReferenceEquals(_detached, other._detached),
            2 => _attachment.Entity == other._attachment.Entity
                && _attachment.TableOwnerId == other._attachment.TableOwnerId
                && _attachment.ReferenceId == other._attachment.ReferenceId,
            _ => false,
        };
    }

    public override bool Equals(object? obj) => obj is ScriptReferenceCanonicalIdentity other && Equals(other);

    public override int GetHashCode() =>
        _kind switch
        {
            0 => 0,
            1 => RuntimeHelpers.GetHashCode(_detached!),
            2 => HashCode.Combine(_attachment.Entity, _attachment.TableOwnerId, _attachment.ReferenceId),
            _ => 0,
        };
}
