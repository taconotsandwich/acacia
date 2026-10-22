using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Theory]
    [InlineData("public class W<T> : EditorWindow { public int Value; }", "generic")]
    [InlineData("public class Outer { private class W : EditorWindow { public int Value; } }", "accessible")]
    [InlineData("public class W : EditorWindow { public object Value; }", "System.Object")]
    [InlineData("public class W : EditorWindow { public int[,] Value; }", "array")]
    [InlineData("public class W : EditorWindow { [SerializeField] private readonly int value; }", "readonly")]
    [InlineData("public class W : EditorWindow { public System.Action Value; }", "System.Action")]
    [InlineData("public class W : EditorWindow { public W(int n) { } public int Value; }", "constructor")]
    [InlineData("[System.Serializable] public class P { public int Value; } public class W : EditorWindow { public P Value; }", "sealed")]
    [InlineData("[System.Serializable] public sealed class P<T> { public T Value; } public class W : EditorWindow { public P<int> Value; }", "nongeneric")]
    [InlineData("[System.Serializable] public sealed class P { public object Value; } public class W : EditorWindow { public P Value; }", "System.Object")]
    [InlineData("public class W : EditorWindow { public System.Collections.Generic.List<object> Values; }", "System.Object")]
    [InlineData("public class W : EditorWindow { [SerializeField] private static int value; }", "static")]
    [InlineData("public class W : EditorWindow { [field: SerializeField] public int Value { get; set; } }", "backing")]
    public void UnsupportedWindowState_IsAGeneratorDiagnostic(string declaration, string reason)
    {
        var fixture = RunEditorGenerator("using Acacia.Editor.Windows; using Acacia.Engine; " + declaration);
        Assert.Contains(fixture.Errors, error => error.Id == "ACACIA702" &&
            error.GetMessage().Contains(reason, StringComparison.OrdinalIgnoreCase));
    }
}
