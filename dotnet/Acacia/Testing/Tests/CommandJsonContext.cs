using System.Text.Json.Serialization;

namespace Acacia.Testing.Tests;

[JsonSerializable(typeof(CommandState))]
internal partial class CommandJsonContext : JsonSerializerContext;
