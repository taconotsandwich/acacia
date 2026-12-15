using System.Text.Json.Serialization;

namespace Acacia.Testing.Tests;

[JsonSerializable(typeof(SelectedState))]
internal sealed partial class SnapshotJsonContext : JsonSerializerContext { }
