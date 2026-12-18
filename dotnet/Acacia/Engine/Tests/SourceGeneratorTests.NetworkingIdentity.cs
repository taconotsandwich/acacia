using System.Collections.Immutable;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// The networking generator binds engine types by their defining assembly, so a user
/// type that reuses an engine name is an ordinary user type.
/// </summary>
public partial class SourceGeneratorTests
{
    [Fact]
    public void NetworkingIdentity_IgnoresSpoofedScriptBaseAndSideAttribute()
    {
        const string userCode = """
            namespace Acacia.Engine
            {
                public abstract class AcaciaScript { }
                public sealed class ServerOnlyAttribute : System.Attribute { }
            }

            namespace Spoof
            {
                [Acacia.Engine.ServerOnly]
                public class EnemyAI : Acacia.Engine.AcaciaScript { }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(result.GeneratedSources, generated =>
            generated.SourceText.ToString().Contains("Spoof.EnemyAI", StringComparison.Ordinal)
        );
    }

    [Fact]
    public void NetworkingIdentity_IgnoresSpoofedNetMessageTypes()
    {
        const string userCode = """
            namespace Acacia.Engine
            {
                public sealed class NetMessageAttribute : System.Attribute { }
            }

            namespace Acacia.Engine.Networking
            {
                public interface INetMessage { }
            }

            namespace Spoof
            {
                [Acacia.Engine.NetMessage]
                public struct Ping : Acacia.Engine.Networking.INetMessage { public uint Sequence; }
            }
            """;

        GeneratorRunResult result = RunNetworkingGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.Empty(result.GeneratedSources);
    }

    [Fact]
    public void NetworkingIdentity_SpoofedRpcContextIsAnOrdinaryParameter()
    {
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Networking;

            namespace Acacia.Engine.Networking
            {
                public sealed class RpcContext { }
            }

            namespace Spoof
            {
                public sealed partial class Pilot : AcaciaScript
                {
                    [ServerRpc]
                    private void Fire(Acacia.Engine.Networking.RpcContext context, int power) { }
                }
            }
            """;

        RunNetworkingGenerator(userCode, out _, out ImmutableArray<Diagnostic> diagnostics);

        Diagnostic unsupported = Assert.Single(diagnostics, d => d.Id == "ACASER001");
        Assert.StartsWith(
            "Parameter 'context' on 'Spoof.Pilot.Fire' uses '",
            unsupported.GetMessage(),
            StringComparison.Ordinal
        );
    }
}
