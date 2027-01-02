namespace Acacia.Engine.Zones;

public sealed class ZoneError : Exception
{
    public ZoneErrorCode Code { get; }
    public new Entity? Source { get; }
    public AssetId? Profile { get; }
    public string? TypeName { get; }
    public string? Field { get; }

    public ZoneError(
        ZoneErrorCode code,
        string message,
        Entity? source = null,
        AssetId? profile = null,
        string? typeName = null,
        string? field = null
    )
        : base(message)
    {
        Code = code;
        Source = source;
        Profile = profile;
        TypeName = typeName;
        Field = field;
    }

    internal static ZoneError From(SettingException error) =>
        new(
            error.Error switch
            {
                SettingErrorCode.InvalidSchema => ZoneErrorCode.InvalidSchema,
                SettingErrorCode.InvalidValue => ZoneErrorCode.InvalidValue,
                _ => ZoneErrorCode.UnknownField,
            },
            error.Message,
            typeName: error.TypeName,
            field: error.Field
        );

    internal static T Translate<T>(Func<T> action)
    {
        try
        {
            return action();
        }
        catch (SettingException error)
        {
            throw From(error);
        }
    }
}
