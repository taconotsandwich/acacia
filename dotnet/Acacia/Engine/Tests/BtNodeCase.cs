#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

/// <summary>Keeps a test's node opaque to xunit's serialization of theory data.</summary>
public sealed record BtNodeCase(BtNode Node);
