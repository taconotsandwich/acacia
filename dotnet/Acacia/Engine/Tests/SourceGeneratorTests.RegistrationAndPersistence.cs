using System.Collections.Immutable;
using System.Text;
using System.Text.Json;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public partial class SourceGeneratorTests
{
    [Fact]
    public void BehaviourRegistrationGenerator_RegistersSealedRuntimeScriptsByWorldName()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public sealed class Player : AcaciaScript, IUpdate
                {
                    public void Update() {}
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRuntimeNameTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult registration = Assert.Single(result.GeneratedSources, s =>
            s.HintName == "ScriptRegistration.g.cs"
        );
        GeneratedSourceResult factory = Assert.Single(result.GeneratedSources, s => s.HintName == "ScriptFactory.g.cs");

        string registrationSource = registration.SourceText.ToString();
        string factorySource = factory.SourceText.ToString();

        Assert.Contains("ScriptRuntime.RegisterManagedScriptFactory<global::MyGame.Player>", registrationSource);
        Assert.Contains(", \"MyGame.Player\",", registrationSource);
        Assert.DoesNotContain(", \"Player\",", registrationSource);
        Assert.Contains("case \"MyGame.Player\":", factorySource);
        Assert.DoesNotContain("case \"Player\":", factorySource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_EmitsCallbackMaskAtFullWidth()
    {
        // The mask literal is emitted as text with a hex format specifier. It
        // is 32 bits wide, so every mask prints all eight digits.
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public sealed class Everything : AcaciaScript,
                    IAwake, IStart, IUpdate, IFixedUpdate, ILateUpdate,
                    IOnEnable, IOnDisable, IOnDestroy,
                    IOnApplicationQuit, IOnApplicationFocusGained, IOnApplicationFocusLost
                {
                    public void Awake() {}
                    public void Start() {}
                    public void Update() {}
                    public void FixedUpdate() {}
                    public void LateUpdate() {}
                    public void OnEnable() {}
                    public void OnDisable() {}
                    public void OnDestroy() {}
                    public void OnApplicationQuit() {}
                    public void OnApplicationFocusGained() {}
                    public void OnApplicationFocusLost() {}
                }

                public sealed class Platform : AcaciaScript,
                    IOnApplicationSuspended, IOnApplicationResumed, IOnLowMemory
                {
                    public void OnApplicationSuspended() {}
                    public void OnApplicationResumed() {}
                    public void OnLowMemory() {}
                }
            }
            """;

        GeneratorRunResult result = RunBehaviourGenerator(
            userCode,
            out Compilation outputCompilation,
            out ImmutableArray<Diagnostic> diagnostics
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        string registrationSource = Assert
            .Single(result.GeneratedSources, s => s.HintName == "ScriptRegistration.g.cs")
            .SourceText.ToString();
        string factorySource = Assert
            .Single(result.GeneratedSources, s => s.HintName == "ScriptFactory.g.cs")
            .SourceText.ToString();

        // All eleven callbacks set is 0x000007FF - three of those bits live above
        // the first byte, so a :X2 specifier would print "0x7FF" and a
        // byte-wide mask would lose them outright.
        Assert.Contains(", 0x000007FF)", registrationSource);
        Assert.Contains(", 0x000007FF, static () =>", registrationSource);
        Assert.Contains("callbackMask = 0x000007FF;", factorySource);
        Assert.DoesNotContain("0x7FF)", registrationSource);
        Assert.DoesNotContain("callbackMask = 0x7FF;", factorySource);
        Assert.Contains("out uint callbackMask", factorySource);

        // The suspend, resume and low-memory callbacks are bits 11 to 13.
        Assert.Contains(", 0x00003800)", registrationSource);
        Assert.Contains("callbackMask = 0x00003800;", factorySource);
    }

    [Fact]
    public void BehaviourRegistrationGenerator_RequireComponent_UsesNativeDescriptorKeysForRenamedWrappers()
    {
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Lighting3D;
            using Acacia.Engine.Navigation3D;
            using Acacia.Engine.Particles2D;
            using Acacia.Engine.Particles3D;
            using Acacia.Engine.Physics2D;
            using Acacia.Engine.Physics3D;
            using Acacia.Engine.Rendering;
            using Acacia.Engine.Rendering3D;
            using Acacia.Engine.Zones;

            namespace MyGame
            {
                [RequireComponent(typeof(ParticleSystem3D))]
                [RequireComponent(typeof(NavMeshAgent3D))]
                [RequireComponent(typeof(NavMeshSurface3D))]
                [RequireComponent(typeof(NavMeshObstacle3D))]
                [RequireComponent(typeof(Collider3D))]
                [RequireComponent(typeof(Collider2D))]
                [RequireComponent(typeof(SkinnedMeshRenderer))]
                [RequireComponent(typeof(Decal))]
                [RequireComponent(typeof(ParticleSystem2D))]
                [RequireComponent(typeof(CpuParticleSystem3D))]
                [RequireComponent(typeof(GpuParticleSystem2D))]
                [RequireComponent(typeof(RectLight))]
                [RequireComponent(typeof(DiscLight))]
                [RequireComponent(typeof(ReflectionProbe))]
                [RequireComponent(typeof(ProbeVolume))]
                [RequireComponent(typeof(TextRenderer))]
                [RequireComponent(typeof(CameraRenderOverrides))]
                [RequireComponent(typeof(Zone2D))]
                [RequireComponent(typeof(Zone3D))]
                public sealed partial class RequiresNativeWrappers : AcaciaScript
                {
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRequireComponentTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = string.Join("\n", result.GeneratedSources.Select(generated => generated.SourceText.ToString()));

        Assert.Contains("acacia.particles3d.ParticleSystem3D", source);
        Assert.Contains("acacia.navigation3d.NavMeshAgent3D", source);
        Assert.Contains("acacia.navigation3d.NavMeshSurface3D", source);
        Assert.Contains("acacia.navigation3d.NavMeshObstacle3D", source);
        Assert.Contains("acacia.physics3d.Collider3D", source);
        Assert.Contains("acacia.physics2d.Collider2D", source);
        Assert.Contains("acacia.render3d.SkinnedMeshRenderer", source);
        Assert.Contains("acacia.render3d.Decal", source);
        Assert.Contains("acacia.particles2d.ParticleSystem2D", source);
        Assert.Contains("acacia.particles3d.CpuParticleSystem3D", source);
        Assert.Contains("acacia.particles2d.GpuParticleSystem2D", source);
        Assert.Contains("acacia.render3d.RectLight", source);
        Assert.Contains("acacia.render3d.DiscLight", source);
        Assert.Contains("acacia.render3d.ReflectionProbe", source);
        Assert.Contains("acacia.render3d.ProbeVolume", source);
        Assert.Contains("acacia.render.TextRenderer", source);
        Assert.Contains("acacia.render.CameraRenderOverrides", source);
        Assert.Contains("acacia.zone.Zone2D", source);
        Assert.Contains("acacia.zone.Zone3D", source);
        Assert.DoesNotContain("acacia.render3d.ParticleSystem3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshAgent3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshSurface3D", source);
        Assert.DoesNotContain("acacia.component.NavMeshObstacle3D", source);
        Assert.DoesNotContain("acacia.component.Collider3D", source);
        Assert.DoesNotContain("acacia.component.Collider2D", source);
        Assert.DoesNotContain("acacia.component.SkinnedMeshRenderer", source);
        Assert.DoesNotContain("acacia.component.Decal", source);
        Assert.DoesNotContain("acacia.component.ParticleSystem2D", source);
    }

    [Fact]
    public void RequireComponent_CustomNamesMatchingInternalDescriptors_AreNotSpecialMapped()
    {
        const string userCode = """
            using Acacia.Engine;

            namespace MyGame
            {
                public sealed partial class WorldTransform3D : AcaciaScript {}
                public sealed partial class WorldTransform2D : AcaciaScript {}
                public sealed partial class RenderLayers : AcaciaScript {}
                public sealed partial class Parent : AcaciaScript {}
                public sealed partial class Children : AcaciaScript {}
                public sealed partial class Name : AcaciaScript {}
                public sealed partial class Tags : AcaciaScript {}
                public sealed partial class Disabled : AcaciaScript {}
                public sealed partial class Tilemap2D : AcaciaScript {}
                public sealed partial class ColliderProps3D : AcaciaScript {}
                public sealed partial class ColliderProps2D : AcaciaScript {}
                public sealed partial class NavMeshAgent : AcaciaScript {}
                public sealed partial class NavMeshSurface : AcaciaScript {}
                public sealed partial class NavMeshObstacle : AcaciaScript {}

                [RequireComponent(typeof(WorldTransform3D))]
                [RequireComponent(typeof(WorldTransform2D))]
                [RequireComponent(typeof(RenderLayers))]
                [RequireComponent(typeof(Parent))]
                [RequireComponent(typeof(Children))]
                [RequireComponent(typeof(Name))]
                [RequireComponent(typeof(Tags))]
                [RequireComponent(typeof(Disabled))]
                [RequireComponent(typeof(Tilemap2D))]
                [RequireComponent(typeof(ColliderProps3D))]
                [RequireComponent(typeof(ColliderProps2D))]
                [RequireComponent(typeof(NavMeshAgent))]
                [RequireComponent(typeof(NavMeshSurface))]
                [RequireComponent(typeof(NavMeshObstacle))]
                public sealed partial class RequiresCustomNames : AcaciaScript
                {
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRequireComponentCustomNamesTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = string.Join("\n", result.GeneratedSources.Select(generated => generated.SourceText.ToString()));

        string[] customNames =
        {
            "WorldTransform3D",
            "WorldTransform2D",
            "RenderLayers",
            "Parent",
            "Children",
            "Name",
            "Tags",
            "Disabled",
            "Tilemap2D",
            "ColliderProps3D",
            "ColliderProps2D",
            "NavMeshAgent",
            "NavMeshSurface",
            "NavMeshObstacle",
        };

        foreach (string name in customNames)
        {
            Assert.Contains($"script://GameAssembly/MyGame.{name}", source);
            Assert.DoesNotContain($"acacia.component.{name}", source);
        }

        string[] removedMappings =
        {
            "acacia.core.WorldTransform3D",
            "acacia.core.WorldTransform2D",
            "acacia.core.RenderLayers",
            "acacia.core.Parent",
            "acacia.core.Children",
            "acacia.core.Name",
            "acacia.core.Tags",
            "acacia.core.Disabled",
            "acacia.render2d.Tilemap2D",
            "acacia.physics3d.ColliderProps3D",
            "acacia.physics2d.ColliderProps2D",
        };

        foreach (string mapping in removedMappings)
            Assert.DoesNotContain(mapping, source);
    }

    [Fact]
    public void RequireComponent_SplitsScriptsFromNativeComponentsAndReadsBaseClasses()
    {
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Navigation3D;

            namespace MyGame
            {
                public sealed partial class Armor : AcaciaScript
                {
                }

                [RequireComponent(typeof(NavMeshAgent3D))]
                public abstract class Walker : AcaciaScript
                {
                }

                [RequireComponent(typeof(Armor))]
                [RequireComponent(typeof(NavMeshAgent3D))]
                public sealed partial class Health : Walker
                {
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorRequireComponentSplitTest",
            new[] { tree },
            PlatformReferences(),
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string registration = Assert
            .Single(result.GeneratedSources, source => source.HintName == "ScriptRegistration.g.cs")
            .SourceText.ToString();
        ulong health = XxHash64.Hash(Encoding.UTF8.GetBytes("MyGame.Health"));
        ulong armor = XxHash64.Hash(Encoding.UTF8.GetBytes("MyGame.Armor"));
        Assert.Contains(
            $"ScriptRuntime.SetScriptRequiredComponents(0x{health:X16}UL, new ulong[] {{ 0x{armor:X16}UL }});",
            registration,
            StringComparison.Ordinal
        );
        Assert.Contains(
            $"ScriptRuntime.SetScriptRequiredNativeComponents(0x{health:X16}UL, new string[] {{ \"acacia.navigation3d."
                + $"NavMeshAgent3D\" }});",
            registration,
            StringComparison.Ordinal
        );

        string source = string.Join("\n", result.GeneratedSources.Select(generated => generated.SourceText.ToString()));
        Assert.Contains("script://GameAssembly/MyGame.Armor", source, StringComparison.Ordinal);
        Assert.DoesNotContain("acacia.component.Armor", source, StringComparison.Ordinal);
    }

    [Fact]
    public void RequireComponent_AnimatorDescriptorKeys_MatchTheSharedRustFixture()
    {
        const string userCode = """
            using Acacia.Engine;
            using Acacia.Engine.Animation2D;
            using Acacia.Engine.Animation3D;

            namespace MyGame
            {
                [RequireComponent(typeof(SpriteAnimator))]
                [RequireComponent(typeof(Animator3D))]
                public sealed partial class RequiresAnimators : AcaciaScript
                {
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "BehaviourRegistrationGeneratorAnimatorDescriptorKeyTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(
            new[] { new BehaviourRegistrationGenerator().AsSourceGenerator() }
        );
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        string source = string.Join("\n", result.GeneratedSources.Select(generated => generated.SourceText.ToString()));

        string fixturePath = Path.Combine(AppContext.BaseDirectory, "Fixtures", "animator_descriptor_keys.json");
        using var fixtureDocument = JsonDocument.Parse(File.ReadAllText(fixturePath));

        int expectedCount = 0;
        foreach (JsonProperty expected in fixtureDocument.RootElement.EnumerateObject())
        {
            string expectedKey = expected.Value.GetString()!;
            Assert.True(
                source.Contains(expectedKey, StringComparison.Ordinal),
                $"Generated manifest is missing the Rust fixture key '{expectedKey}' "
                    + $"for component '{expected.Name}'."
            );
            Assert.DoesNotContain($"acacia.component.{expected.Name}", source);
            expectedCount++;
        }

        Assert.Equal(2, expectedCount);
    }

    [Fact]
    public void PersistenceGenerator_RegistersSchemasWithoutRuntimeReflection()
    {
        const string userCode = """
            using Acacia.Engine.Persistence;

            namespace MyGame
            {
                [System.Serializable, Options]
                public partial class GameOptions
                {
                    public float MasterVolume = 1.0f;
                    public int QualityLevel = 2;
                }

                [System.Serializable]
                public class PlayerStats
                {
                    public int Health = 100;
                    public double Xp;
                }

                [System.Serializable]
                public class PlayerSave
                {
                    public string CurrentLevel = "";
                    public int[] UnlockedAchievements = System.Array.Empty<int>();
                    public System.Collections.Generic.List<int> Scores = new();
                    public PlayerStats Stats = new PlayerStats();
                }

                public static class Boot
                {
                    public static void Register()
                    {
                        SaveSystem.Register<PlayerSave>();
                        SaveSystem.Write("slot_0", new PlayerSave());
                        _ = SaveSystem.Read<PlayerSave>("slot_0");
                        _ = SaveSystem.ReadOrDefault<PlayerSave>("slot_0");
                    }
                }
            }
            """;

        SyntaxTree tree = CSharpSyntaxTree.ParseText(
            userCode,
            cancellationToken: TestContext.Current.CancellationToken
        );
        MetadataReference[] references = PlatformReferences();
        CSharpCompilation compilation = CSharpCompilation.Create(
            "PersistenceGeneratorTest",
            new[] { tree },
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary)
        );

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new PersistenceGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(
            compilation,
            out Compilation outputCompilation,
            out var diagnostics,
            TestContext.Current.CancellationToken
        );

        Assert.DoesNotContain(diagnostics, d => d.Severity == DiagnosticSeverity.Error);
        Assert.DoesNotContain(outputCompilation.GetDiagnostics(TestContext.Current.CancellationToken), d =>
            d.Severity == DiagnosticSeverity.Error
        );

        GeneratorRunResult result = Assert.Single(driver.GetRunResult().Results);
        GeneratedSourceResult generated = Assert.Single(result.GeneratedSources);
        string source = generated.SourceText.ToString();

        Assert.Contains("PersistenceRegistry.RegisterOptions<global::MyGame.GameOptions>", source);
        Assert.Contains("PersistenceRegistry.RegisterSave<global::MyGame.PlayerSave>", source);
        const string create = "new global::Acacia.Engine.CompilerServices.";
        Assert.Contains(create + "PersistenceTypeSchema(", source);
        Assert.Contains(create + "PersistenceFieldSchema(\"master_volume\", \"float\")", source);
        Assert.Contains(create + "PersistenceFieldSchema(\"unlocked_achievements\", \"int[]\")", source);
        Assert.Contains(
            create + "PersistenceFieldSchema(\"scores\", \"System.Collections.Generic.List<int>\")",
            source
        );
        Assert.Contains(create + "PersistenceFieldSchema(\"stats\", \"MyGame.PlayerStats\")", source);
        Assert.DoesNotContain("System.Reflection", source);
        Assert.DoesNotContain("GetProperties", source);
        Assert.DoesNotContain("GetFields", source);
        Assert.DoesNotContain("GetProperty", source);
        Assert.DoesNotContain("GetField", source);
    }
}
