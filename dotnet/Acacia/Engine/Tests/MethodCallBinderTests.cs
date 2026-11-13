using Acacia.Engine.Timeline;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>A script the generator lists a method table for; the tests use it as a table's type.</summary>
internal sealed partial class MethodCallTargetScript : AcaciaScript
{
    public void Fire() { }
}

[CollectionDefinition(Name, DisableParallelization = true)]
public sealed class ScriptMethodTableCollection
{
    public const string Name = "Script method tables";
}

/// <summary>
/// Tests for <see cref="MethodCallBinder"/> and the script method tables it resolves targets
/// from. A live entity needs the native runtime, so the binder tests stop at the empty-target
/// check, which comes right after a target resolves.
/// </summary>
[Collection(ScriptMethodTableCollection.Name)]
public sealed class MethodCallBinderTests : IDisposable
{
    private const string SimpleName = "LevelEvents";
    private const string FullName = "Game.Events.LevelEvents";

    public MethodCallBinderTests() => ScriptRuntime.ClearManagedScriptFactories();

    public void Dispose() => ScriptRuntime.ClearManagedScriptFactories();

    private static void Register(string fullName, Action<MethodCallTargetScript>? fire = null) =>
        ScriptRuntime.RegisterScriptMethods<MethodCallTargetScript>(SimpleName, fullName, method => method switch
        {
            "Fire" => fire ?? (static _ => { }),
            _ => null,
        });

    private static InvalidOperationException Enter(string typeName, string methodName) =>
        Assert.Throws<InvalidOperationException>(() =>
            new MethodCallBinder().OnClipEnter(default, MethodCallClip("clip", 0f, typeName, methodName)));

    [Fact]
    public void NonMethodCallClip_Throws()
    {
        Assert.Throws<ArgumentException>(() => new MethodCallBinder().OnClipEnter(default, Clip("clip", 0f, 1f)));
    }

    [Fact]
    public void UnregisteredScript_IsNotResolvable()
    {
        Assert.Contains("is not resolvable", Enter("TypeThatDoesNotExist", "Fire").Message);
    }

    [Fact]
    public void UnknownMethod_IsNotResolvable()
    {
        Register(FullName);

        Assert.Contains("is not resolvable", Enter(FullName, "Missing").Message);
    }

    [Theory]
    [InlineData(FullName)]
    [InlineData(SimpleName)]
    public void RegisteredScript_ResolvesByFullOrSimpleName(string typeName)
    {
        Register(FullName);

        Assert.Contains("target is empty", Enter(typeName, "Fire").Message);
    }

    [Fact]
    public void SharedSimpleName_ResolvesOnlyByFullName()
    {
        Register(FullName);
        Register("Other.LevelEvents");

        Assert.Null(ScriptRuntime.FindScriptMethods(SimpleName));
        Assert.Equal(FullName, ScriptRuntime.FindScriptMethods(FullName)?.FullName);
        Assert.Equal("Other.LevelEvents", ScriptRuntime.FindScriptMethods("Other.LevelEvents")?.FullName);
        Assert.Contains("is not resolvable", Enter(SimpleName, "Fire").Message);
    }

    [Fact]
    public void ReregisteringFullName_KeepsSimpleName()
    {
        Register(FullName);
        Register(FullName);

        Assert.Equal(FullName, ScriptRuntime.FindScriptMethods(SimpleName)?.FullName);
    }

    [Fact]
    public void ClearManagedScriptFactories_DropsTables()
    {
        Register(FullName);

        ScriptRuntime.ClearManagedScriptFactories();

        Assert.Null(ScriptRuntime.FindScriptMethods(FullName));
        Assert.Null(ScriptRuntime.FindScriptMethods(SimpleName));
    }

    [Fact]
    public void Table_InvokesNamedMethodOnScript()
    {
        var fired = new List<MethodCallTargetScript>();
        Register(FullName, fired.Add);
        ScriptMethodTable table = ScriptRuntime.FindScriptMethods(FullName)!;
        var script = new MethodCallTargetScript();

        Assert.True(table.HasMethod("Fire"));
        Assert.False(table.HasMethod("Missing"));
        table.Invoke(script, "Fire");

        Assert.Same(script, Assert.Single(fired));
        Assert.Throws<InvalidOperationException>(() => table.Invoke(script, "Missing"));
    }
}
