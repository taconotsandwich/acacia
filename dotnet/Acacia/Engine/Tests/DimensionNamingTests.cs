using System.Reflection;
using System.Text;
using Xunit;

namespace Acacia.Engine.Tests;

/// <summary>
/// Dimension-taxonomy ratchet for the public managed API surface. acacia spells
/// its dimensions explicitly in BOTH directions: a public type that belongs to
/// exactly one dimension carries a <c>2D</c> or <c>3D</c> suffix
/// (<c>Camera3D</c>, <c>Animator2D</c>, <c>AnimationClip2D</c> /
/// <c>AnimationClip3D</c>), and a dimension-neutral type carries none
/// (<c>Component</c>, <c>Node</c>, <c>NavMesh</c>).
/// </summary>
/// <remarks>
/// <para>
/// The sweep reflects over the real engine assembly this project references, so
/// it sees generated and woven types too. Classification is mechanical wherever
/// the assembly can answer the question by itself:
/// </para>
/// <list type="bullet">
/// <item>the <c>IComponent2D</c> / <c>IComponent3D</c> markers state a type's
/// dimension, so the name must agree with the marker and vice versa;</item>
/// <item>a suffixed type proves its stem is a dimensioned concept, so a public
/// type spelled exactly like that stem is ambiguous unless it is declared
/// neutral;</item>
/// <item>a namespace whose leaf ends in a dimension token (<c>Lighting2D</c>)
/// dimensions everything declared in it;</item>
/// <item>the token itself is spelled <c>2D</c>/<c>3D</c>, never <c>2d</c>,
/// <c>3d</c>, <c>TwoD</c> or <c>ThreeD</c>, on types and public members alike.</item>
/// </list>
/// <para>
/// Everything the mechanism cannot decide is curated below: <see
/// cref="DimensionNeutralTypeNames"/> names the types that are genuinely shared
/// by both dimensions, and <see cref="UnsuffixedDimensionTypes"/> records the
/// violations that exist today. Renaming a shipped C# API needs the repo
/// owner's sign-off, so those stay named as they are and stay listed here; the
/// value of the test is the ratchet, which is that no NEW violation can land.
/// </para>
/// </remarks>
public class DimensionNamingTests
{
    private const string ConventionFile = "dotnet/Acacia/Engine/Tests/DimensionNamingTests.cs";

    private const string Convention =
        "Convention: a public type that belongs to exactly one dimension carries an explicit "
        + "2D/3D suffix (Camera3D, Animator2D); a dimension-neutral type carries none "
        + "(Component, Node, NavMesh).";

    private const string MarkerRule = "component-marker-without-suffix";
    private const string SuffixRule = "component-suffix-without-marker";
    private const string TwinRule = "unsuffixed-twin";
    private const string NamespaceRule = "dimension-namespace";
    private const string TypeSpellingRule = "type-token-spelling";
    private const string MemberSpellingRule = "member-token-spelling";

    /// <summary>Dimension tokens that are never a legal spelling in this codebase.</summary>
    private static readonly string[] NonCanonicalTokens = new[] { "2d", "3d", "TwoD", "ThreeD" };

    private static readonly Assembly EngineAssembly = typeof(Component).Assembly;

    /// <summary>
    /// Every public type of the engine assembly, ordered by ordinal full name so
    /// the report is byte-identical on every host and culture.
    /// </summary>
    private static readonly IReadOnlyList<Type> PublicTypes = EngineAssembly
        .GetExportedTypes()
        .OrderBy(type => type.FullName ?? type.Name, StringComparer.Ordinal)
        .ToArray();

    /// <summary>
    /// Curated dimension-NEUTRAL names. Each one is spelled exactly like the stem
    /// of a suffixed type and is genuinely shared by both dimensions, so the
    /// missing suffix is the convention working, not failing.
    /// </summary>
    private static readonly IReadOnlySet<string> DimensionNeutralTypeNames =
        new SortedSet<string>(StringComparer.Ordinal)
        {
            "AcaciaScript", // base script type; AcaciaScript2D / AcaciaScript3D specialise it
            "Component",    // base component type; Component2D / Component3D specialise it
            "NavMesh",      // documented neutral facade: area costs and tiled baking only
            "Node",         // base node type; Node2D / Node3D specialise it
            "Renderer",     // base renderer component; Renderer2D / Renderer3D specialise it
        };

    /// <summary>
    /// Suffixed names whose trailing token is not a game dimension at all, so
    /// they must not contribute a dimensioned stem to <see cref="TwinRule"/>.
    /// </summary>
    private static readonly IReadOnlySet<string> NonDimensionalSuffixes =
        new SortedSet<string>(StringComparer.Ordinal)
        {
            "Texture2D", // the rank of an image, not the dimension of a world: 3D materials sample it
        };

    /// <summary>
    /// REAL VIOLATIONS: dimension-specific public types shipped without a suffix.
    /// Renaming a public C# API is the repo owner's call, so every entry stays
    /// until that call is made. Nothing may be added here without the same call.
    /// </summary>
    private static readonly IReadOnlyDictionary<string, string> UnsuffixedDimensionTypes =
        new SortedDictionary<string, string>(StringComparer.Ordinal)
        {
            ["CameraBlend"] = "3D Cinemachine blend, gated to the acacia-render3d package; CameraBlend2D is the counterpart.",
            ["CameraBrain"] = "3D Cinemachine brain component, gated to acacia-render3d; CameraBrain2D is the counterpart.",
            ["CameraState"] = "3D Cinemachine camera state, gated to acacia-render3d; CameraState2D is the counterpart.",
            ["JointType"] = "3D joint kind generated into FfiTypes.g.cs by acacia-bindgen; JointType2D is the counterpart, and a rename moves the Rust descriptor too.",
            ["NavMeshHit"] = "3D navmesh query result (Vector3 position and normal); NavMeshHit2D is the counterpart.",
            ["NavPath"] = "3D navmesh path (Vector3 waypoints); NavPath2D is the counterpart.",
            ["NodePose"] = "3D pose read and written by Transform3D; NodePose3D already exists with the identical shape.",
            ["ObstacleShape"] = "3D navmesh obstacle shape declared in NavMeshObstacle3D.cs; ObstacleShape2D is the counterpart.",
            ["Tilemap"] = "derives Component2D, so it is a 2D component whose name claims the whole domain.",
            ["VideoPlayer"] = "derives Component3D, so the marker says 3D while the name says neutral; the base or the name is wrong.",
        };

    /// <summary>
    /// Public members whose lowercase dimension token is an on-disk serialization
    /// key rather than an API name. These are authored data field names, so the
    /// snake_case spelling is the storage convention, not naming drift.
    /// </summary>
    private static readonly IReadOnlyDictionary<string, string> SerializationKeyMembers =
        new SortedDictionary<string, string>(StringComparer.Ordinal)
        {
            ["LayerSettings.collision_matrix_2d"] = "AcaciaData settings field; the name is the layers.toml key.",
            ["LayerSettings.collision_matrix_3d"] = "AcaciaData settings field; the name is the layers.toml key.",
        };

    private static readonly IReadOnlyDictionary<string, string> Excused =
        Merge(UnsuffixedDimensionTypes, SerializationKeyMembers);

    private static readonly Lazy<IReadOnlyList<Violation>> LazyViolations = new(Sweep);

    private readonly record struct Violation(string Rule, string Name, string Detail);

    [Fact]
    public void PublicSurface_IsActuallySwept()
    {
        // Anti-vacuity guard: a reflection sweep that observes nothing passes
        // every other assertion in this file for the wrong reason.
        Assert.True(
            PublicTypes.Count >= 100,
            $"the engine assembly exported only {PublicTypes.Count} public types; the dimension sweep is not "
            + "seeing the real API surface.");
    }

    [Fact]
    public void DimensionMarkedComponents_CarryTheMatchingSuffix()
    {
        AssertClean(MarkerRule, "A component states its dimension through IComponent2D / IComponent3D; the name must say the same thing.");
    }

    [Fact]
    public void DimensionSuffixedComponents_CarryTheMatchingMarker()
    {
        AssertClean(SuffixRule, "A 2D/3D suffixed component must implement the marker interface for that dimension.");
    }

    [Fact]
    public void DimensionedTypes_ShipNoUnsuffixedTwin()
    {
        AssertClean(
            TwinRule,
            "A suffixed type proves its stem is dimensioned, so a public type spelled exactly like that stem is "
            + "ambiguous unless it is genuinely shared by both dimensions.");
    }

    [Fact]
    public void TypesInADimensionNamespace_CarryTheMatchingSuffix()
    {
        AssertClean(NamespaceRule, "A namespace whose leaf ends in a dimension token dimensions every type declared in it.");
    }

    [Fact]
    public void PublicTypeNames_SpellDimensionTokensCanonically()
    {
        AssertClean(TypeSpellingRule, "The dimension token is spelled 2D or 3D, never 2d, 3d, TwoD or ThreeD.");
    }

    [Fact]
    public void PublicMemberNames_SpellDimensionTokensCanonically()
    {
        AssertClean(MemberSpellingRule, "The dimension token is spelled 2D or 3D on members too.");
    }

    [Fact]
    public void RecordedNamingExceptions_AreStillViolations()
    {
        var violating = new HashSet<string>(
            LazyViolations.Value.Select(violation => violation.Name),
            StringComparer.Ordinal);
        var declared = DeclaredNames();

        // An exception whose type is absent is not stale: a package-filtered
        // engine build compiles a subset of the surface.
        var stale = Excused.Keys
            .Where(name => declared.Contains(name) && !violating.Contains(name))
            .OrderBy(name => name, StringComparer.Ordinal)
            .ToArray();

        var report = new StringBuilder();
        report.Append(stale.Length).Append(" recorded dimension-naming exception(s) no longer violate anything.\n");
        foreach (var name in stale)
            report.Append("  ").Append(name).Append('\n');
        report.Append("Delete them from ").Append(ConventionFile).Append(" so the ratchet keeps tightening.\n");

        Assert.True(stale.Length == 0, report.ToString());
    }

    private static void AssertClean(string rule, string rationale)
    {
        var violations = LazyViolations.Value
            .Where(violation => StringComparer.Ordinal.Equals(violation.Rule, rule)
                && !Excused.ContainsKey(violation.Name))
            .ToArray();

        var report = new StringBuilder();
        report.Append(violations.Length).Append(" dimension-naming violation(s) [").Append(rule).Append("].\n");
        report.Append(Convention).Append('\n');
        report.Append(rationale).Append('\n');
        foreach (var violation in violations)
            report.Append("  ").Append(violation.Name).Append(": ").Append(violation.Detail).Append('\n');
        report.Append("Fix the name, or -- only with the repo owner's sign-off on a public API rename -- record it in ")
            .Append("UnsuffixedDimensionTypes in ").Append(ConventionFile).Append(" with a one-line reason.\n");

        Assert.True(violations.Length == 0, report.ToString());
    }

    private static IReadOnlyList<Violation> Sweep()
    {
        var violations = new List<Violation>();
        SweepTypes(violations);
        SweepTwins(violations);
        SweepMembers(violations);
        return violations
            .OrderBy(violation => violation.Rule, StringComparer.Ordinal)
            .ThenBy(violation => violation.Name, StringComparer.Ordinal)
            .ThenBy(violation => violation.Detail, StringComparer.Ordinal)
            .ToArray();
    }

    private static void SweepTypes(List<Violation> violations)
    {
        foreach (var type in PublicTypes)
        {
            string name = SimpleName(type);
            string suffix = DimensionSuffix(name);
            bool marks2D = Marks(type, typeof(IComponent2D));
            bool marks3D = Marks(type, typeof(IComponent3D));

            if (marks2D && marks3D)
            {
                violations.Add(new Violation(
                    MarkerRule,
                    name,
                    "implements IComponent2D and IComponent3D; a type belongs to at most one dimension"));
            }
            else if (marks2D && !StringComparer.Ordinal.Equals(suffix, "2D"))
            {
                violations.Add(new Violation(MarkerRule, name, "implements IComponent2D but the name has no 2D suffix"));
            }
            else if (marks3D && !StringComparer.Ordinal.Equals(suffix, "3D"))
            {
                violations.Add(new Violation(MarkerRule, name, "implements IComponent3D but the name has no 3D suffix"));
            }

            if (suffix.Length != 0 && IsComponent(type))
            {
                bool marked = StringComparer.Ordinal.Equals(suffix, "2D") ? marks2D : marks3D;
                if (!marked)
                {
                    violations.Add(new Violation(
                        SuffixRule,
                        name,
                        $"is a {suffix} component but does not implement IComponent{suffix}"));
                }
            }

            string namespaceSuffix = DimensionSuffix(NamespaceLeaf(type));
            if (namespaceSuffix.Length != 0 && !StringComparer.Ordinal.Equals(suffix, namespaceSuffix))
            {
                violations.Add(new Violation(
                    NamespaceRule,
                    name,
                    $"is declared in namespace `{type.Namespace}` but the name has no {namespaceSuffix} suffix"));
            }

            foreach (var token in NonCanonicalTokens)
            {
                if (name.Contains(token, StringComparison.Ordinal))
                {
                    violations.Add(new Violation(
                        TypeSpellingRule,
                        name,
                        $"spells a dimension token as `{token}`"));
                }
            }
        }
    }

    private static void SweepTwins(List<Violation> violations)
    {
        var publicNames = new HashSet<string>(PublicTypes.Select(SimpleName), StringComparer.Ordinal);
        var stems = new SortedDictionary<string, SortedSet<string>>(StringComparer.Ordinal);

        foreach (var name in publicNames)
        {
            if (DimensionSuffix(name).Length == 0 || NonDimensionalSuffixes.Contains(name))
                continue;

            string stem = name[..^2];
            if (stem.Length == 0 || !publicNames.Contains(stem) || DimensionNeutralTypeNames.Contains(stem))
                continue;

            if (!stems.TryGetValue(stem, out var counterparts))
            {
                counterparts = new SortedSet<string>(StringComparer.Ordinal);
                stems[stem] = counterparts;
            }

            counterparts.Add(name);
        }

        foreach (var (stem, counterparts) in stems)
        {
            violations.Add(new Violation(
                TwinRule,
                stem,
                $"is the unsuffixed twin of {string.Join(", ", counterparts)}"));
        }
    }

    private static void SweepMembers(List<Violation> violations)
    {
        const BindingFlags Flags = BindingFlags.Public
            | BindingFlags.Instance
            | BindingFlags.Static
            | BindingFlags.DeclaredOnly;

        foreach (var type in PublicTypes)
        {
            var members = type.GetMembers(Flags)
                .Where(member => member.MemberType != MemberTypes.NestedType)
                .Where(member => member is not MethodBase method || !method.IsSpecialName)
                .OrderBy(member => member.Name, StringComparer.Ordinal)
                .ToArray();

            foreach (var member in members)
            {
                foreach (var token in NonCanonicalTokens)
                {
                    if (member.Name.Contains(token, StringComparison.Ordinal))
                    {
                        violations.Add(new Violation(
                            MemberSpellingRule,
                            $"{SimpleName(type)}.{member.Name}",
                            $"spells a dimension token as `{token}`"));
                    }
                }
            }
        }
    }

    private static HashSet<string> DeclaredNames()
    {
        const BindingFlags Flags = BindingFlags.Public
            | BindingFlags.Instance
            | BindingFlags.Static
            | BindingFlags.DeclaredOnly;

        var declared = new HashSet<string>(StringComparer.Ordinal);
        foreach (var type in PublicTypes)
        {
            string name = SimpleName(type);
            declared.Add(name);
            foreach (var member in type.GetMembers(Flags))
                declared.Add($"{name}.{member.Name}");
        }

        return declared;
    }

    private static IReadOnlyDictionary<string, string> Merge(
        params IReadOnlyDictionary<string, string>[] sources)
    {
        var merged = new SortedDictionary<string, string>(StringComparer.Ordinal);
        foreach (var source in sources)
        {
            foreach (var entry in source)
                merged[entry.Key] = entry.Value;
        }

        return merged;
    }

    private static bool Marks(Type type, Type marker) => marker.IsAssignableFrom(type) && type != marker;

    private static bool IsComponent(Type type) => typeof(Component).IsAssignableFrom(type) && type != typeof(Component);

    /// <summary>The type name without generic arity, so <c>Foo`1</c> reads as <c>Foo</c>.</summary>
    private static string SimpleName(Type type)
    {
        string name = type.Name;
        int arity = name.IndexOf('`', StringComparison.Ordinal);
        return arity < 0 ? name : name[..arity];
    }

    private static string NamespaceLeaf(Type type)
    {
        string declared = type.Namespace ?? string.Empty;
        int separator = declared.LastIndexOf('.');
        return separator < 0 ? declared : declared[(separator + 1)..];
    }

    private static string DimensionSuffix(string name)
    {
        if (name.EndsWith("2D", StringComparison.Ordinal))
            return "2D";

        return name.EndsWith("3D", StringComparison.Ordinal) ? "3D" : string.Empty;
    }
}
