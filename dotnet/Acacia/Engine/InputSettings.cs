namespace Acacia.Engine;

/// <summary>Project-wide input configuration such as the default control scheme and input log capacity.</summary>
[ProjectSettings("input")]
public class InputSettings : AcaciaData
{
    /// <summary>Name of the default control scheme used when no scheme is explicitly selected.</summary>
    public string default_scheme = "KeyboardMouse";

    /// <summary>Maximum number of input events retained in the per-frame input log.</summary>
    public int log_capacity = 120;
}
