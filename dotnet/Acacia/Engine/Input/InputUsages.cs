namespace Acacia.Engine.Input;

public static class InputUsages
{
    public static InputUsage Submit => new(InputNames.Parse(3, "Submit"u8));
    public static InputUsage Cancel => new(InputNames.Parse(3, "Cancel"u8));
    public static InputUsage Navigate => new(InputNames.Parse(3, "Navigate"u8));
    public static InputUsage Menu => new(InputNames.Parse(3, "Menu"u8));
}
