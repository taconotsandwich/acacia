using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Replication copies a [Replicated] field's native storage and never calls
/// <c>INetSerializable.Write</c> or <c>Read</c>, so a field that stores an
/// INetSerializable type, directly or inside a replicated aggregate, fails to
/// compile instead of silently skipping the type's own codec.
/// </summary>
public partial class SourceGeneratorTests
{
    [Fact]
    public void ReplicatedNetSerializableFieldsAreRejected()
    {
        const string userCode = """
            using System;
            using System.Collections.Generic;
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace Game;

            [Serializable]
            public struct Packed : INetSerializable
            {
                public int Value;
                public void Write(ref NetWriter writer) => writer.WriteI32(Value);
                public void Read(ref NetReader reader) => Value = reader.ReadI32();
            }

            [Serializable] public struct Holder { public int Hp; public Packed Inner; }

            public partial class Carrier : AcaciaScript
            {
                [Replicated] public Packed Direct;
                [Replicated] public Holder Nested;
                [Replicated] public List<Holder> Listed = new();
                [Replicated] public int Plain;
                public Packed Unreplicated;
            }
            """;

        RunBehaviourGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic[] errors = diagnostics.Where(d => d.Id == "ACACIA015").ToArray();
        Assert.All(errors, error => Assert.Equal(DiagnosticSeverity.Error, error.Severity));
        Assert.Equal(
            new[] { "Direct", "Listed", "Nested" },
            errors
                .Select(error =>
                    error
                        .Location.SourceTree!.GetText(TestContext.Current.CancellationToken)
                        .ToString(error.Location.SourceSpan)
                )
                .Order()
        );
        Assert.Equal(
            "[Replicated] field 'Direct' on 'Game.Carrier' cannot be replicated: "
                + "'Game.Packed' implements INetSerializable, and INetSerializable types cannot be [Replicated] "
                + "because replication copies the field's native storage and never calls Write or Read",
            errors.Single(error => error.GetMessage().Contains("'Direct'", StringComparison.Ordinal)).GetMessage()
        );
        Assert.Contains(
            "'Game.Packed' at 'Nested.Inner' implements INetSerializable",
            errors.Single(error => error.GetMessage().Contains("'Nested'", StringComparison.Ordinal)).GetMessage(),
            StringComparison.Ordinal
        );
        Assert.Contains(
            "'Game.Packed' at 'Listed.Inner' implements INetSerializable",
            errors.Single(error => error.GetMessage().Contains("'Listed'", StringComparison.Ordinal)).GetMessage(),
            StringComparison.Ordinal
        );
    }
}
