namespace Acacia.Engine;

public sealed class SettingError : Exception
{
    public SettingErrorCode Code { get; }
    public string? TypeName { get; }
    public string? Field { get; }

    public SettingError(SettingErrorCode code, string message, string? typeName = null, string? field = null)
        : base(message)
    {
        Code = code;
        TypeName = typeName;
        Field = field;
    }
}
