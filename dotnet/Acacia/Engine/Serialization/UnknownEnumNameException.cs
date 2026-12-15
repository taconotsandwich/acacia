namespace Acacia.Engine.Serialization;

/// <summary>A stored enum name that is not a member of the enum.</summary>
internal sealed class UnknownEnumNameException(string message) : FormatException(message);
