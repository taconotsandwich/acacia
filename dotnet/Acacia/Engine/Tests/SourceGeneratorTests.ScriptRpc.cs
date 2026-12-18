using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData("public partial class Actor : AcaciaScript", "[ServerRpc] public static void Apply() {}")]
    [InlineData(
        "public partial class Actor : AcaciaScript",
        "[ServerRpc] public async void Apply() { await System.Threading.Tasks.Task.Yield(); }"
    )]
    [InlineData("public partial class Actor : AcaciaScript", "[ServerRpc] public void Apply<T>() {}")]
    [InlineData("public partial class Actor : AcaciaScript", "[ServerRpc] public void Apply(ref uint value) {}")]
    [InlineData(
        "public partial class Actor : AcaciaScript",
        "[ServerRpc] public void Apply(uint value) {} public void Apply() {}"
    )]
    [InlineData("public partial class Actor : AcaciaScript", "[ServerRpc] [ClientRpc] public void Apply() {}")]
    [InlineData("public partial class Actor : AcaciaScript", "[ServerRpc] public virtual void Apply() {}")]
    [InlineData("public class Actor : AcaciaScript", "[ServerRpc] public void Apply() {}")]
    [InlineData("public partial class Actor", "[ServerRpc] public void Apply() {}")]
    public void NetworkingGeneratorRejectsUncallableRpcDeclarations(string declaration, string method)
    {
        var result = RunNetworkingGenerator(
            $"using Acacia.Engine; using Acacia.Engine.Networking; namespace Game {{ {declaration} {{ {method} }} }}",
            out _,
            out _
        );
        Assert.Contains(result.Diagnostics, diagnostic => diagnostic.Id == "ACACIA107");
    }

    [Fact]
    public void NetworkingGeneratorCombinesPartialDeclarationsIntoOneReceiver()
    {
        var result = RunNetworkingGenerator(
            """
            using Acacia.Engine;
            using Acacia.Engine.Networking;
            namespace Game;
            public partial class Actor : AcaciaScript {}
            public partial class Actor
            {
                [ServerRpc] private void Apply(uint value) {}
            }
            """,
            out Compilation output,
            out var diagnostics
        );
        Assert.DoesNotContain(result.Diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );
    }

    [Theory]
    [InlineData("public class Actor<T> : AcaciaScript")]
    [InlineData("public abstract class Actor : AcaciaScript")]
    [InlineData("file class Actor : AcaciaScript")]
    [InlineData("public class Actor")]
    public void NetworkingGeneratorRejectsUnregisterableContractTypes(string declaration)
    {
        var result = RunNetworkingGenerator(
            "using Acacia.Engine; using Acacia.Engine.Networking; "
                + $"namespace Game {{ [NetworkContract(\"Game.Player\")] {declaration} {{ }} }}",
            out _,
            out _
        );
        Assert.Contains(result.Diagnostics, diagnostic => diagnostic.Id == "ACACIA107");
    }

    [Fact]
    public void NetworkingGeneratorRegistersContractWithoutRpcOrPartialDeclaration()
    {
        var result = RunNetworkingGenerator(
            """
            using Acacia.Engine;
            using Acacia.Engine.Networking;
            namespace Client;
            [NetworkContract("Game.Player")]
            internal class PlayerView : AcaciaScript {}
            """,
            out Compilation output,
            out var diagnostics
        );
        Assert.DoesNotContain(result.Diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(diagnostics, diagnostic => diagnostic.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), diagnostic =>
            diagnostic.Severity == DiagnosticSeverity.Error
        );
        string generated = string.Join("\n", result.GeneratedSources.Select(source => source.SourceText.ToString()));
        ulong expected = global::Acacia.SourceGenerator.XxHash64.Hash(
            System.Text.Encoding.UTF8.GetBytes("Game.Player")
        );
        Assert.Contains($"RegisterNetworkContract<global::Client.PlayerView>(0x{expected:X16}UL)", generated);
    }
}
