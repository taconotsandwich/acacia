namespace Acacia.Engine.UI;

public readonly record struct UIActionId(uint Value)
{
    public static UIActionId None => default;
    public bool IsNone => Value == 0;

    public static UIActionId FromName(string name)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(name);
        uint hash = 0x811c9dc5u;
        foreach (byte value in System.Text.Encoding.UTF8.GetBytes(name))
        {
            hash ^= value;
            hash *= 0x01000193u;
        }
        return new(hash == 0 ? 1 : hash);
    }
}
