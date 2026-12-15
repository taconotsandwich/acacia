using System.Collections.Immutable;
using System.Text.RegularExpressions;
using Acacia.Shared;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The RPC signature two peers compare at the handshake names a struct's
/// fields and an enum's members with their values, so builds that renamed or
/// swapped same-typed fields, or renumbered an enum, refuse each other
/// instead of misreading the bytes.
/// </summary>
public partial class SourceGeneratorTests
{
    private const string SignatureNetworking = """
using System;
using Acacia.Engine;
using Acacia.Engine.Networking;

namespace Game
{
    [Serializable]
    public struct Hit
    {
        FIELDS
    }

    public enum Kind { ENUM }

    public sealed partial class Target : AcaciaScript
    {
        [ServerRpc]
        private void Strike(Hit hit, Kind kind) { }
    }
}
""";

    [Fact]
    public void RpcSignatureNamesStructFieldsAndEnumMembers()
    {
        string Signature(string fields, string members)
        {
            string source = SignatureNetworking.Replace("FIELDS", fields).Replace("ENUM", members);
            GeneratorRunResult result = RunNetworkingGenerator(
                source,
                out _,
                out ImmutableArray<Diagnostic> diagnostics
            );
            Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
            string registration = Assert.Single(result.GeneratedSources).SourceText.ToString();
            return Regex.Match(registration, @"new\(0x[0-9A-F]{16}UL, (0x[0-9A-F]{16})UL").Groups[1].Value;
        }

        const string Fields = "public int Damage; public int Armor;";
        const string Members = "Melee = 0, Ranged = 1";
        string baseline = Signature(Fields, Members);
        ulong expected = XxHash3.HashUtf8("acacia.rpc:struct<Damage:i32,Armor:i32>,enum<Melee=0,Ranged=1>");
        Assert.Equal($"0x{expected:X16}", baseline);

        Assert.NotEqual(baseline, Signature("public int Armor; public int Damage;", Members));
        Assert.NotEqual(baseline, Signature("public int Damage; public int Shield;", Members));
        Assert.NotEqual(baseline, Signature(Fields, "Ranged = 0, Melee = 1"));
        Assert.NotEqual(baseline, Signature(Fields, "Melee = 0, Ranged = 2"));
        Assert.NotEqual(baseline, Signature(Fields, "Melee = 0, Thrown = 1"));
    }
}
