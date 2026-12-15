using System.Text.Json;

namespace Acacia.Testing;

public sealed record RecordedInput(ulong Frame, JsonElement Command);
