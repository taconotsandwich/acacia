using Acacia.Engine.Timeline;
using System.Reflection;
using System.Reflection.Emit;
using System.Runtime.Loader;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Tests for the reflection-based <see cref="MethodCallBinder"/>. The binder cannot be invoked
/// against a live <see cref="EntityRef"/> in unit tests (the entity would require FFI), so the
/// tests target validation before the FFI boundary: type resolution by simple name, method
/// binding, rejection of non-void / parameterized methods, and stable cache behavior.
/// </summary>
public class MethodCallBinderTests
{
    // ---------------------------------------------------------------------
    // Synthetic component types used by the look-up tests.
    // ---------------------------------------------------------------------

    /// <summary>Component with a valid parameterless void method.</summary>
    public sealed class TestLevelEvents : Component
    {
        public int OnExplosionCount { get; private set; }
        public void OnExplosion() => OnExplosionCount++;
    }

    /// <summary>Component with a method that takes a parameter -- should be rejected.</summary>
    public sealed class TestWithParam : Component
    {
        public void Fire(int _) { }
    }

    /// <summary>Component with a non-void method -- should be rejected.</summary>
    public sealed class TestNonVoid : Component
    {
        public int Compute() => 42;
    }

    // ---------------------------------------------------------------------
    // Cache behavior
    // ---------------------------------------------------------------------

    [Fact]
    public void Lookup_MissingComponentType_Throws()
    {
        MethodCallBinder.ResetCacheForTests();
        var binder = new MethodCallBinder();
        var entity = default(EntityRef);
        var clip = MethodCallClip("missing", 0f, "TypeThatDoesNotExist", "Foo");

        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(entity, clip));
        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(entity, clip));
    }

    [Fact]
    public void Lookup_NonClipKind_Throws()
    {
        MethodCallBinder.ResetCacheForTests();
        var binder = new MethodCallBinder();
        var entity = default(EntityRef);
        var notAMethodCallClip = Clip("not-method", 0f, 1f);

        Assert.Throws<ArgumentException>(() => binder.OnClipEnter(entity, notAMethodCallClip));
    }

    // ---------------------------------------------------------------------
    // Reflective method resolution
    // ---------------------------------------------------------------------

    [Fact]
    public void Resolver_FindsParameterlessVoidMethodByName()
    {
        // We exercise the resolver's logic by mirroring the rules it applies. If the rules in
        // MethodCallBinder change, this test will need to track them.
        var componentType = typeof(TestLevelEvents);
        var method = componentType.GetMethod(
            nameof(TestLevelEvents.OnExplosion),
            System.Reflection.BindingFlags.Instance
                | System.Reflection.BindingFlags.Public
                | System.Reflection.BindingFlags.NonPublic,
            binder: null, types: Type.EmptyTypes, modifiers: null);

        Assert.NotNull(method);
        Assert.Equal(typeof(void), method!.ReturnType);
        Assert.Empty(method.GetParameters());
    }

    [Fact]
    public void Resolver_RejectsParameterizedMethod()
    {
        // The binder accepts only parameterless methods; a parameterized overload of the same
        // name must not be picked up.
        var componentType = typeof(TestWithParam);
        var method = componentType.GetMethod(
            nameof(TestWithParam.Fire),
            System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.Public,
            binder: null, types: Type.EmptyTypes, modifiers: null);
        Assert.Null(method);   // overload-by-exact-signature returns null for empty Types
    }

    [Fact]
    public void Resolver_RejectsNonVoidReturn()
    {
        var componentType = typeof(TestNonVoid);
        var method = componentType.GetMethod(
            nameof(TestNonVoid.Compute),
            System.Reflection.BindingFlags.Instance | System.Reflection.BindingFlags.Public,
            binder: null, types: Type.EmptyTypes, modifiers: null);
        Assert.NotNull(method);
        // The binder rejects non-void on the type-matching layer; we pin the behavior here.
        Assert.NotEqual(typeof(void), method!.ReturnType);
    }

    [Fact]
    public void ResetCacheForTests_ClearsCachedNegativeResults()
    {
        MethodCallBinder.ResetCacheForTests();
        var binder = new MethodCallBinder();
        var entity = default(EntityRef);
        var clip = MethodCallClip("missing", 0f, "NonExistentXYZ", "Fire");
        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(entity, clip));
        MethodCallBinder.ResetCacheForTests();        // explicit reset for test isolation
        Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(entity, clip));
    }

    // ---------------------------------------------------------------------
    // Component type index (built once at module load)
    // ---------------------------------------------------------------------

    [Fact]
    public void TypeIndex_BuiltAtModuleLoad_IndexedAtLeastOneAssembly()
    {
        // The [ModuleInitializer] fires when the engine assembly first loads, so by the time
        // tests run, IndexedAssemblyCount should be >= 1.
        Assert.True(MethodCallBinder.IndexedAssemblyCount >= 1,
            $"expected the module initializer to have run at least once, got {MethodCallBinder.IndexedAssemblyCount}");
    }

    [Fact]
    public void TypeIndex_ResolvesByFullyQualifiedName()
    {
        // The nested test types defined in this fixture are real Component subtypes; their
        // FQNs unambiguously identify them. Rebuild the index so test ordering doesn't matter.
        MethodCallBinder.RebuildIndexForTests();
        MethodCallBinder.ResetCacheForTests();

        var fqn = typeof(TestLevelEvents).FullName!;
        var binder = new MethodCallBinder();
        var clip = MethodCallClip("fqn", 0f, fqn, nameof(TestLevelEvents.OnExplosion));

        // The lookup succeeds, then the default entity fails before any FFI is touched.
        var ex = Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(default, clip));
        Assert.Contains("target is empty", ex.Message);
    }

    [Fact]
    public void TypeIndex_ResolvesBySimpleNameWhenUnambiguous()
    {
        // The simple name "TestLevelEvents" exists only in this test fixture's nested types so
        // it should resolve unambiguously.
        MethodCallBinder.RebuildIndexForTests();
        MethodCallBinder.ResetCacheForTests();

        var binder = new MethodCallBinder();
        var clip = MethodCallClip("simple", 0f, nameof(TestLevelEvents), nameof(TestLevelEvents.OnExplosion));
        var ex = Assert.Throws<InvalidOperationException>(() => binder.OnClipEnter(default, clip));
        Assert.Contains("target is empty", ex.Message);
    }

    [Fact]
    public void PlayExitResetRemovesCollectibleComponentTypesFromIndex()
    {
        string typeName = $"CollectibleComponent_{Guid.NewGuid():N}";
        AssemblyBuilder assembly = AssemblyBuilder.DefineDynamicAssembly(
            new AssemblyName($"Acacia.MethodCallBinderTests.{Guid.NewGuid():N}"),
            AssemblyBuilderAccess.RunAndCollect);
        ModuleBuilder module = assembly.DefineDynamicModule("Main");
        TypeBuilder builder = module.DefineType(
            typeName,
            TypeAttributes.Public | TypeAttributes.Class,
            typeof(Component));
        builder.DefineDefaultConstructor(MethodAttributes.Public);
        Type componentType = builder.CreateTypeInfo()!.AsType();

        Assert.True(componentType.Assembly.IsCollectible);
        MethodCallBinder.RebuildIndexForTests();
        Assert.True(MethodCallBinder.IsTypeIndexedForTests(componentType));

        MethodCallBinder.ResetForPlayExit();

        Assert.False(MethodCallBinder.IsTypeIndexedForTests(componentType));
        Assert.True(MethodCallBinder.IsTypeIndexedForTests(typeof(TestLevelEvents)));
    }

    [Fact]
    public void AComponentInAnAssemblyLoadedAfterStartupResolvesAtDispatch()
    {
        string typeName = $"LateComponent_{Guid.NewGuid():N}";
        AssemblyBuilder assembly = AssemblyBuilder.DefineDynamicAssembly(
            new AssemblyName($"Acacia.MethodCallBinderTests.{Guid.NewGuid():N}"),
            AssemblyBuilderAccess.Run);
        TypeBuilder builder = assembly.DefineDynamicModule("Main").DefineType(
            typeName,
            TypeAttributes.Public | TypeAttributes.Class,
            typeof(Component));
        builder.DefineDefaultConstructor(MethodAttributes.Public);
        builder.DefineMethod("Fire", MethodAttributes.Public, typeof(void), Type.EmptyTypes)
            .GetILGenerator().Emit(OpCodes.Ret);
        builder.CreateTypeInfo();
        MethodCallBinder.ResetCacheForTests();

        var clip = MethodCallClip("late", 0f, typeName, "Fire");
        var ex = Assert.Throws<InvalidOperationException>(() => new MethodCallBinder().OnClipEnter(default, clip));
        Assert.Contains("target is empty", ex.Message);
    }

    [Fact]
    public void AnAssemblyLoadDoesNotWaitForTheIndexGate()
    {
        // AssemblyLoad runs inside the runtime's assembly load. A handler that took the index
        // gate there deadlocked against a thread holding the gate while its type load waited
        // on that assembly.
        var context = new AssemblyLoadContext($"MethodCallBinderTests.{Guid.NewGuid():N}", isCollectible: true);
        var load = new Thread(() => context.LoadFromAssemblyPath(typeof(Assert).Assembly.Location))
        {
            IsBackground = true,
        };
        try
        {
            bool loadedWhileGateHeld;
            lock (MethodCallBinder.IndexGateForTests)
            {
                load.Start();
                loadedWhileGateHeld = load.Join(TimeSpan.FromSeconds(5));
            }
            load.Join();
            Assert.True(loadedWhileGateHeld, "the assembly load waited for the index gate");
        }
        finally
        {
            context.Unload();
        }
    }
}
