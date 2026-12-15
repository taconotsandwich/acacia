namespace Acacia.Engine.Tests;

[Serializable]
public struct TreeRange<T>
{
    public T min;
    public T max;

    [SerializeField]
    private T step;

    public T Step
    {
        get => step;
        set => step = value;
    }
}
