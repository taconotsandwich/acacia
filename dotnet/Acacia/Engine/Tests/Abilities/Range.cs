namespace Acacia.Engine.Tests.Abilities;

[Serializable]
public struct Range<T>
    where T : struct
{
    public T min;
    public T max;
}
