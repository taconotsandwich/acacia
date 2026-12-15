using Acacia.Engine.Serialization;

namespace Acacia.Weaver.TestFixtures;

[Serializable]
public sealed class GenericReferencePayload<T> : IReferencePayload
{
    public T Value = default!;

    public int Tail = 9;

    public T ReadValue() => Value;

    public void WriteValue(T value) => Value = value;

    public int ReadTail() => Tail;

    public void WriteTail(int value) => Tail = value;
}
