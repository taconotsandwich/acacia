namespace Acacia.Engine;

public readonly struct InputUsage : IEquatable<InputUsage>
{
    internal InputUsage(uint id) => Id = id;
    internal uint Id { get; }
    public static InputUsage None => default;
    public bool IsNone => Id == 0;
    public string Name => InputNames.Read(Id);
    public static bool TryParse(string name, out InputUsage usage)
    {
        usage = new(InputNames.Parse(3, name));
        return !usage.IsNone;
    }
    public bool Equals(InputUsage other) => Id == other.Id;
    public override bool Equals(object? other) => other is InputUsage usage && Equals(usage);
    public override int GetHashCode() => Id.GetHashCode();
    public static bool operator ==(InputUsage a, InputUsage b) => a.Equals(b);
    public static bool operator !=(InputUsage a, InputUsage b) => !a.Equals(b);
}

public static class InputUsages
{
    public static InputUsage Submit => new(InputNames.Parse(3, "Submit"u8));
    public static InputUsage Cancel => new(InputNames.Parse(3, "Cancel"u8));
    public static InputUsage Navigate => new(InputNames.Parse(3, "Navigate"u8));
    public static InputUsage Menu => new(InputNames.Parse(3, "Menu"u8));
}
