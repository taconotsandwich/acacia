namespace Acacia.Engine.Zones;

public enum ZoneErrorCode : byte
{
    InvalidShape,
    InvalidTransform,
    InvalidValue,
    InvalidSchema,
    UnknownType,
    UnknownField,
    SchemaConflict,
    StaleBinding,
    StaleHandle,
    InsufficientCapacity,
    WrongThread,
    UnavailableContent,
}
