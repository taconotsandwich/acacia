namespace Acacia.Engine.Zones;

/// <summary>A zone operation failed for the reason <see cref="Error"/> gives.</summary>
public sealed class ZoneException : InvalidOperationException
{
    public ZoneErrorCode Error { get; }

    /// <summary>The zone at fault, when one zone is.</summary>
    public Entity? Entity { get; }

    /// <summary>The zone profile at fault, when one profile is.</summary>
    public AssetRef<ZoneProfileAsset>? Profile { get; }
    public string? TypeName { get; }
    public string? Field { get; }

    internal ZoneException(
        ZoneErrorCode code,
        string message,
        Entity? entity = null,
        AssetRef<ZoneProfileAsset>? profile = null,
        string? typeName = null,
        string? field = null
    )
        : base(message)
    {
        Error = code;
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
