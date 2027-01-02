namespace Acacia.Engine.Zones;

/// <summary>A zone operation failed for the reason <see cref="Code"/> gives.</summary>
public sealed class ZoneException : InvalidOperationException
{
    public ZoneErrorCode Code { get; }

    /// <summary>The zone at fault, when one zone is.</summary>
    public Entity? Entity { get; }

    public AssetId? Profile { get; }
    public string? TypeName { get; }
    public string? Field { get; }

    public ZoneException(
        ZoneErrorCode code,
        string message,
        Entity? entity = null,
        AssetId? profile = null,
        string? typeName = null,
        string? field = null
    )
        : base(message)
    {
        Code = code;
        Entity = entity;
        Profile = profile;
        TypeName = typeName;
        Field = field;
    }

    internal static ZoneException From(SettingException error) =>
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
