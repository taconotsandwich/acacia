#nullable enable

using Acacia.Engine.Behavior;

namespace Acacia.Engine.Tests;

/// <summary>Keeps a test's node opaque to xunit's serialization of theory data.</summary>
public sealed class BtNodeCase
{
    internal BtNodeCase(BtNode node) => Node = node;

    internal BtNode Node { get; }
}
