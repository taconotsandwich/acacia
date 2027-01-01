using System.Runtime.CompilerServices;
using System.Text;
using System.Text.Json;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    private const string FakeRouteSource = """
        namespace Acacia.Editor.Routes {
            public enum RouteScope { Launcher, Project, Session, Window }
            public enum RouteKind { Query, Mutation }
            [System.AttributeUsage(System.AttributeTargets.Method)]
            public sealed class RouteAttribute(string name) : System.Attribute {
                public RouteScope Scope { get; set; }
                public RouteKind Kind { get; set; }
                public bool Agent { get; set; }
                public string Description { get; set; } = "";
            }
        }
        """;

    // Routes are named by the method they are declared on, which starts every message.
    private static Dictionary<string, string> RouteRefusals(string methods)
    {
        var fixture = RunEditorGenerator(
            "using Acacia.Editor.Routes;\n" + FakeRouteSource + "\npublic class Routes {\n" + methods + "\n}\n"
        );
        return fixture
            .Errors.Where(error => error.Id == "ACACIA701")
            .Select(error => error.GetMessage())
            .ToDictionary(message => message.Split("on 'Routes.")[1].Split('(', '<')[0]);
    }

    [Fact]
    public void Routes_RejectUnsupportedSignaturesAtCompilation()
    {
        var refusals = RouteRefusals(
            """
            [Route("Fixture.Project.Instance", Scope = RouteScope.Project, Kind = RouteKind.Mutation, Agent = true)]
            public bool Instance() => true;
            [Route("Fixture.Project.Generic", Scope = RouteScope.Project, Kind = RouteKind.Mutation, Agent = true)]
            public static T Generic<T>(T value) => value;
            [Route("Fixture.Project.Detached", Scope = RouteScope.Project, Kind = RouteKind.Mutation, Agent = true)]
            public static async void Detached() { await System.Threading.Tasks.Task.Yield(); }
            [Route("Fixture.Project.Ref", Scope = RouteScope.Project, Kind = RouteKind.Mutation, Agent = true)]
            public static void Ref(ref int value) { }
            [Route("Fixture.Project.Hidden", Scope = RouteScope.Project, Kind = RouteKind.Mutation, Agent = true)]
            private static void Hidden() { }
            [Route("Fixture.Project.Kept", Scope = RouteScope.Project, Kind = RouteKind.Mutation, Agent = true)]
            public static void Kept() { }
            """
        );
        Assert.Equal(["Detached", "Generic", "Hidden", "Instance", "Ref"], refusals.Keys.Order());
        foreach (var name in new[] { "Detached", "Generic", "Hidden", "Instance" })
            Assert.Contains("must be accessible, static and not generic", refusals[name]);
        Assert.Contains("owned JSON", refusals["Ref"]);
    }

    [Fact]
    public void Routes_RejectAMissingOrUnknownScopeAndKindAndARepeatedName()
    {
        var refusals = RouteRefusals(
            """
            [Route("Fixture.Editor.Session.NoScope")] public static void NoScope() { }
            [Route("Fixture.Editor.Session.BadScope", Scope = (RouteScope)9, Kind = RouteKind.Mutation, Agent = true)]
            public static void BadScope() { }
            [Route("Fixture.Editor.Session.BadKind", Scope = RouteScope.Session, Kind = (RouteKind)9, Agent = true)]
            public static void BadKind() { }
            [Route("Fixture.Editor.Session.NoKind", Scope = RouteScope.Session, Agent = true)]
            public static void NoKind() { }
            [Route("Fixture.Editor.Session.NoAgent", Scope = RouteScope.Session, Kind = RouteKind.Query)]
            public static void NoAgent() { }
            [Route("Fixture.Editor.Session.Same", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
            public static void First() { }
            [Route("Fixture.Editor.Session.Same", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
            public static void Second() { }
            """
        );
        Assert.Equal(["BadKind", "BadScope", "NoAgent", "NoKind", "NoScope", "Second"], refusals.Keys.Order());
        Assert.Contains("the scope must be Launcher, Project, Session or Window.", refusals["NoScope"]);
        Assert.Contains("the scope must be Launcher, Project, Session or Window.", refusals["BadScope"]);
        Assert.Contains("the kind must be Query or Mutation.", refusals["BadKind"]);
        Assert.Contains("the kind must be Query or Mutation.", refusals["NoKind"]);
        Assert.Contains("Agent must say whether an agent may list and run the route.", refusals["NoAgent"]);
        Assert.Contains("another route already declares 'Fixture.Editor.Session.Same'.", refusals["Second"]);
    }

    private static string RouteNames([CallerFilePath] string sourceFile = "") =>
        File.ReadAllText(
            Path.Combine(
                Path.GetDirectoryName(sourceFile)!,
                "../../../../crates/acacia-scripting-tools/tests/fixtures/route_names.json"
            )
        );

    // The Rust side holds its own rule to these same names, in acacia-scripting-tools.
    [Fact]
    public void Routes_TakeExactlyTheSharedRouteNames()
    {
        using var names = JsonDocument.Parse(RouteNames());
        var methods = new StringBuilder();
        var refused = new List<string>();
        foreach (var entry in names.RootElement.EnumerateArray())
        {
            var method = $"Case{methods.Length}";
            var scope = entry.GetProperty("scope").GetString()!;
            methods
                .Append("[Route(")
                .Append(SymbolDisplay.FormatLiteral(entry.GetProperty("name").GetString()!, quote: true))
                .Append(", Scope = RouteScope.")
                .Append(char.ToUpperInvariant(scope[0]))
                .Append(scope, 1, scope.Length - 1)
                .Append(", Kind = RouteKind.Mutation, Agent = true)] public static void ")
                .Append(method)
                .AppendLine("() { }");
            if (!entry.GetProperty("valid").GetBoolean())
                refused.Add(method);
        }
        Assert.NotEmpty(refused);
        Assert.Equal(refused.Order(), RouteRefusals(methods.ToString()).Keys.Order());
    }

    [Theory]
    [InlineData("Launcher", "Fixture.Launcher.Run", "Query", "true")]
    [InlineData("Project", "Fixture.Project.Run", "Mutation", "false")]
    [InlineData("Session", "Fixture.Editor.Session.Run", "Query", "false")]
    [InlineData("Window", "Fixture.Editor.Window.Run", "Mutation", "true")]
    public void Routes_ListTheirScopeKindAndAgentMark(string scope, string name, string kind, string agent)
    {
        var fixture = RunEditorGenerator(
            "using Acacia.Editor.Routes;\n"
                + FakeRouteSource
                + $"\npublic class Routes {{ [Route(\"{name}\", Scope = RouteScope.{scope}, Kind = RouteKind.{kind}, "
                + $"Agent = {agent}, Description = \"Run it.\")] public static void Run() {{ }} }}"
        );
        Assert.Contains(fixture.Output.SyntaxTrees, tree =>
            tree.ToString()
                .Contains(
                    $"(\"{name}\", \"Run it.\", global::Acacia.Editor.Routes.RouteScope.{scope}, "
                        + $"global::Acacia.Editor.Routes.RouteKind.{kind}, {agent}, static "
                )
        );
    }
}
