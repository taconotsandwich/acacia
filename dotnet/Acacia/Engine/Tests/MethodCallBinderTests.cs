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

    private const string RustName = "game::LevelEvents";
    private const ulong RustScriptType = 42;
    private static readonly EntityRef Target = new(new Entity { Bits = 7 });

    private readonly List<(ulong Entity, ulong ScriptType, string Method)> _nativeCalls = [];
    private StatusCode _nativeStatus = StatusCode.Ok;

    public MethodCallBinderTests()
    {
        ScriptRuntime.ClearManagedScriptFactories();
        NativeScriptMethods.Lookup = static (_, _) => default;
        NativeScriptMethods.Invoke = (entity, scriptType, method) =>
        {
            _nativeCalls.Add((entity.Bits, scriptType, method));
            return _nativeStatus;
        };
    }

    public void Dispose()
    {
        ScriptRuntime.ClearManagedScriptFactories();
        NativeScriptMethods.Reset();
    }

    /// <summary>Rust tables that own <paramref name="typeName"/> with the given match kind and a <c>Fire</c> method.</summary>
    private static void RegisterRust(string typeName, ScriptMethodMatch match) =>
        NativeScriptMethods.Lookup = (name, method) => name == typeName
            ? new NativeMethodTarget(match, match is ScriptMethodMatch.FullName or ScriptMethodMatch.SimpleName ? RustScriptType : 0, method == "Fire")
            : default;

    private static void Register(string fullName, Action<MethodCallTargetScript>? fire = null) =>
        ScriptRuntime.RegisterScriptMethods<MethodCallTargetScript>(SimpleName, fullName, method => method switch
        {
            "Fire" => fire ?? (static _ => { }),
            _ => null,
        });

    private static InvalidOperationException Enter(string typeName, string methodName, EntityRef entity = default) =>
        Assert.Throws<InvalidOperationException>(() => Fire(typeName, methodName, entity));

    private static void Fire(string typeName, string methodName, EntityRef entity) =>
        new MethodCallBinder().OnClipEnter(entity, MethodCallClip("clip", 0f, typeName, methodName));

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

    [Theory]
    [InlineData(RustName, true)]
    [InlineData(SimpleName, false)]
    public void RustScript_ResolvesWhenNoCSharpScriptOwnsTheName(string typeName, bool fullName)
    {
        RegisterRust(typeName, fullName ? ScriptMethodMatch.FullName : ScriptMethodMatch.SimpleName);

        Fire(typeName, "Fire", Target);

        Assert.Equal((7UL, RustScriptType, "Fire"), Assert.Single(_nativeCalls));
    }

    [Fact]
    public void SimpleNameOwnedByBothLanguages_IsNotResolvable()
    {
        Register(FullName);
        RegisterRust(SimpleName, ScriptMethodMatch.SimpleName);

        Assert.Contains("is not resolvable", Enter(SimpleName, "Fire", Target).Message);
        Assert.Empty(_nativeCalls);
    }

    [Fact]
    public void SharedRustSimpleName_IsNotResolvable()
    {
        RegisterRust(SimpleName, ScriptMethodMatch.SharedSimpleName);

        Assert.Contains("is not resolvable", Enter(SimpleName, "Fire", Target).Message);
        Assert.Empty(_nativeCalls);
    }

    [Fact]
    public void CSharpFullName_SkipsTheRustLookup()
    {
        Register(FullName);
        NativeScriptMethods.Lookup = static (_, _) => throw new InvalidOperationException("Rust lookup ran.");

        Assert.Contains("target is empty", Enter(FullName, "Fire").Message);
    }

    [Fact]
    public void RustScript_UnknownMethodOrEmptyTarget_DoesNotInvoke()
    {
        RegisterRust(RustName, ScriptMethodMatch.FullName);

        Assert.Contains("is not resolvable", Enter(RustName, "Missing", Target).Message);
        Assert.Contains("target is empty", Enter(RustName, "Fire").Message);
        Assert.Empty(_nativeCalls);
    }

    [Theory]
    [InlineData(false)]
    [InlineData(true)]
    public void RustScript_MissingOnTarget_ReportsTheComponent(bool entityDead)
    {
        RegisterRust(RustName, ScriptMethodMatch.FullName);
        _nativeStatus = entityDead ? StatusCode.EntityDead : StatusCode.ComponentNotFound;

        Assert.Contains($"does not have a '{RustName}' component", Enter(RustName, "Fire", Target).Message);
    }
}
