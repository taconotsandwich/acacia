namespace Acacia.Engine.Serialization;

internal sealed class ScriptReferenceCanonicalValue : IEquatable<ScriptReferenceCanonicalValue>
{
    internal ScriptReferenceCanonicalValue(
        byte[] bytes,
        ScriptReferenceCanonicalSlot[] slots)
    {
        Bytes = bytes;
        Slots = slots;
    }

    internal byte[] Bytes { get; }
    internal ScriptReferenceCanonicalSlot[] Slots { get; }

    public bool Equals(ScriptReferenceCanonicalValue? other)
    {
        if (other is null || !Bytes.AsSpan().SequenceEqual(other.Bytes) ||
            Slots.Length != other.Slots.Length)
        {
            return false;
        }
        for (int index = 0; index < Slots.Length; index++)
        {
            if (Slots[index].Offset != other.Slots[index].Offset ||
                !Slots[index].Identity.Equals(other.Slots[index].Identity))
            {
                return false;
            }
        }
        return true;
    }

    public override bool Equals(object? obj) =>
        obj is ScriptReferenceCanonicalValue other && Equals(other);

    public override int GetHashCode()
    {
        var hash = new HashCode();
        foreach (byte value in Bytes)
            hash.Add(value);
        foreach (ScriptReferenceCanonicalSlot slot in Slots)
        {
            hash.Add(slot.Offset);
            hash.Add(slot.Identity);
        }
        return hash.ToHashCode();
    }
}
