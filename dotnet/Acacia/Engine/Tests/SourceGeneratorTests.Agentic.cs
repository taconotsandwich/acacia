using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void AgenticTools_RejectUnsupportedSignaturesAtCompilation()
    {
        const string source = """
            namespace Acacia.Editor.Agentic {
                public enum AgenticToolKind { Mutation, Query }
                [System.AttributeUsage(System.AttributeTargets.Method)]
                public sealed class AgenticToolAttribute(string name) : System.Attribute {
                    public string Description { get; set; } = "";
                    public AgenticToolKind Kind { get; set; }
                }
            }
            public class Tools {
                [Acacia.Editor.Agentic.AgenticTool("fixture.instance")] public bool Instance() => true;
                [Acacia.Editor.Agentic.AgenticTool("fixture.generic")] public static T Generic<T>(T value) => value;
                [Acacia.Editor.Agentic.AgenticTool("fixture.task")]
                public static async void Detached() { await System.Threading.Tasks.Task.Yield(); }
                [Acacia.Editor.Agentic.AgenticTool("fixture.ref")] public static void Ref(ref int value) { }
                [Acacia.Editor.Agentic.AgenticTool("fixture.private")] private static void Hidden() { }
            }
            """;
        var fixture = RunEditorGenerator(source);
        var diagnostics = fixture.Errors.Where(error => error.Id == "ACACIA701").ToArray();
        Assert.Equal(5, diagnostics.Length);
        Assert.Contains(diagnostics, error => error.GetMessage().Contains("static"));
        Assert.Contains(diagnostics, error => error.GetMessage().Contains("owned JSON"));
    }
}
