namespace Acacia.Engine;

/// <summary>Thrown when a setting schema or value breaks a rule of settings.</summary>
public sealed class SettingException : InvalidOperationException
{
    /// <summary>What kind of failure it is.</summary>
    public SettingErrorCode Error { get; }

    /// <summary>The type the setting belongs to, when known.</summary>
    public string? TypeName { get; }

    /// <summary>The setting, when known.</summary>
    public string? Field { get; }

    internal SettingException(SettingErrorCode error, string message, string? typeName = null, string? field = null)
        : base(message)
    {
        Error = error;
        TypeName = typeName;
        Field = field;
    }
}
