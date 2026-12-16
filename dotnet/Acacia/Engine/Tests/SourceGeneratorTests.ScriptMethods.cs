using System.Collections.Immutable;
using System.Text.RegularExpressions;
using Microsoft.CodeAnalysis;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void ScriptMethodTables_ListCallableParameterlessVoidMethods()
    {
        GeneratorRunResult result = RunBehaviourGenerator(
            """
            using System;
            using Acacia.Engine;

            namespace Game
            {
                public abstract class EventsBase : AcaciaScript
                {
                    public void FromBase() { }
                    public virtual void Ping() { }
                    protected void ProtectedBase() { }
                }

                public partial class LevelEvents : EventsBase
                {
                    public void Explode() { }
                    public void Explode(int power) { }
                    internal void Arm() { }
                    protected internal void Shared() { }
                    public override void Ping() { }
                    [Obsolete] public void Old() { }
                    public void @event() { }
                    public void Charge(int power) { }
                    public int Count() => 0;
                    public static void Global() { }
                    public void Generic<T>() { }
                    protected void Guarded() { }
                    private void Hidden() { }
                }

                public partial class Quiet : AcaciaScript
                {
                    private void Hidden() { }
                }
            }
            """,
            out Compilation output,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(output.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error || d.Id is "CS0612" or "CS0618"
        );
        string registration = Assert
            .Single(result.GeneratedSources, s => s.HintName == "ScriptRegistration.g.cs")
            .SourceText.ToString();

        Assert.Contains(
            "RegisterScriptMethods<global::Game.LevelEvents>(\"LevelEvents\", \"Game.LevelEvents\",",
            registration
        );
        Assert.DoesNotContain("\"Game.Quiet\", static method", registration);
        Assert.Equal(
            new[] { "Arm", "Explode", "FromBase", "Old", "Ping", "Shared", "event" },
            Regex
                .Matches(registration, "\"(\\w+)\" => static script => script\\.@?\\1\\(\\),")
                .Select(match => match.Groups[1].Value)
        );
        Assert.Contains("script.@event()", registration);
        EmitImage(output);
    }
}
