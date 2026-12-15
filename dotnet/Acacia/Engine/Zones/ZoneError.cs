namespace Acacia.Engine.Zones;

public sealed class ZoneError : Exception
{
    public ZoneErrorCode Code { get; }
    public new EntityRef? Source { get; }
    public AssetId? Profile { get; }
    public string? TypeName { get; }
    public string? Field { get; }

    public ZoneError(
        ZoneErrorCode code,
        string message,
        EntityRef? source = null,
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
}
