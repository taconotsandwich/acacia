using System.Text.Json.Serialization;
using Xunit;

namespace Acacia.Testing.Tests;

public sealed record CommandState(string Name, int Count);
