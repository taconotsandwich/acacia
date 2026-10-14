// Tests for the TweenBinding runtime API and the TweenBindingGenerator
// build-time diagnostic. The native bridge is not loaded in this fixture,
// so we do not invoke Tween.Float / Tween.Color end-to-end here -- that
// path is covered by the Rust tween FFI suite in
// crates/acacia-tween/tests/integration/ffi.rs.

using System.Collections.Immutable;
using System.Numerics;
using System.Runtime.InteropServices;
using Acacia.Engine.Tweening;
using Acacia.SourceGenerator;
using Microsoft.CodeAnalysis;
using Microsoft.CodeAnalysis.CSharp;
using Xunit;

namespace Acacia.Engine.Tests;

public class TweenBindingTests
{
    [Fact]
    public void CompatibilityDescriptorsAllowComponentZeroAndDistinguishDefaults()
    {
        var binding = new TweenBinding(0, 0);
        Assert.NotEqual(default, binding);
        binding.Validate(nameof(binding));
        Assert.Throws<ArgumentException>(() => default(TweenBinding).Validate("binding"));
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Health
    {
        public float Value;
        public uint Padding;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct TailedFloat
    {
        public uint Pad;
        public float Tail;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Tint
    {
        public Vector4 Color;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct TwoColors
    {
        public Vector4 Primary;
        public Vector4 Secondary;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BadlyTyped
    {
        public int Length;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct BadColor
    {
        public Vector3 NotAColor;
    }

    static TweenBindingTests()
    {
        // Register the test struct types with the ECS bridge so that
        // TweenBinding can produce a non-zero ComponentType. Production code
        // paths register via Ecs.RegisterComponentTypeId during startup, so
        // we mirror that here. UIntPtr values are arbitrary in unit tests --
        // the FFI is not exercised.
        Ecs.RegisterComponentTypeId<Health>((UIntPtr)100);
        Ecs.RegisterComponentTypeId<TailedFloat>((UIntPtr)101);
        Ecs.RegisterComponentTypeId<Tint>((UIntPtr)102);
        Ecs.RegisterComponentTypeId<TwoColors>((UIntPtr)103);
    }

    [Fact]
    public void Of_FloatField_ReturnsBinding()
    {
        TweenBinding binding = TweenBinding.Of<Health>(h => h.Value);
        Assert.Equal(0u, binding.ByteOffset);
        Assert.Equal(100u, binding.ComponentType);
    }

    [Fact]
    public void Of_FloatFieldAtNonZeroOffset_ReturnsCorrectByteOffset()
    {
        TweenBinding binding = TweenBinding.Of<TailedFloat>(t => t.Tail);
        Assert.Equal((uint)Marshal.OffsetOf<TailedFloat>(nameof(TailedFloat.Tail)), binding.ByteOffset);
        Assert.Equal(4u, binding.ByteOffset);
        Assert.Equal(101u, binding.ComponentType);
    }

    [Fact]
    public void OfColor_Vec4Field_ReturnsBinding()
    {
        TweenBinding binding = TweenBinding.OfColor<Tint>(t => t.Color);
        Assert.Equal(0u, binding.ByteOffset);
        Assert.Equal(102u, binding.ComponentType);
    }

    [Fact]
    public void OfColor_SecondVec4_HasCorrectOffset()
    {
        TweenBinding primary = TweenBinding.OfColor<TwoColors>(t => t.Primary);
        TweenBinding secondary = TweenBinding.OfColor<TwoColors>(t => t.Secondary);
        Assert.Equal(0u, primary.ByteOffset);
        Assert.Equal((uint)Marshal.OffsetOf<TwoColors>(nameof(TwoColors.Secondary)), secondary.ByteOffset);
    }

    [Fact]
    public void TwoBindingsForSameField_AreEqual()
    {
        TweenBinding a = TweenBinding.Of<Health>(h => h.Value);
        TweenBinding b = TweenBinding.Of<Health>(h => h.Value);
        Assert.Equal(a, b);
        Assert.True(a == b);
        Assert.Equal(a.GetHashCode(), b.GetHashCode());
    }

    [Fact]
    public void BindingsForDifferentFields_Differ()
    {
        TweenBinding a = TweenBinding.OfColor<TwoColors>(t => t.Primary);
        TweenBinding b = TweenBinding.OfColor<TwoColors>(t => t.Secondary);
        Assert.NotEqual(a, b);
        Assert.True(a != b);
    }

    [Fact]
    public void Of_NonFieldSelector_Throws()
    {
        // Method calls and arithmetic are not direct field accesses.
        Assert.Throws<ArgumentException>(() =>
            TweenBinding.Of<Health>(h => h.Value + 1f));
    }

    [Fact]
    public void Of_NullSelector_Throws()
    {
        Assert.Throws<ArgumentNullException>(() =>
            TweenBinding.Of<Health>(null!));
    }

    [Fact]
    public void OfColor_NullSelector_Throws()
    {
        Assert.Throws<ArgumentNullException>(() =>
            TweenBinding.OfColor<Tint>(null!));
    }

    // ---- Build-time diagnostic tests ----

    private const string TweenBindingStubs = @"
using System.Linq.Expressions;
using System.Numerics;
namespace Acacia.Engine.Tweening
{
    public readonly struct TweenBinding
    {
        public readonly uint ComponentType;
        public readonly uint ByteOffset;
        public TweenBinding(uint c, uint o) { ComponentType = c; ByteOffset = o; }
        public static TweenBinding Of<T>(Expression<System.Func<T, float>> s) where T : struct
            => throw new System.InvalidOperationException();
        public static TweenBinding OfColor<T>(Expression<System.Func<T, Vector4>> s) where T : struct
            => throw new System.InvalidOperationException();
    }
}
";

    private static ImmutableArray<Diagnostic> RunTweenGenerator(string userSource)
    {
        SyntaxTree[] trees =
        {
            CSharpSyntaxTree.ParseText(TweenBindingStubs),
            CSharpSyntaxTree.ParseText(userSource),
        };

        string? trustedPlatformAssemblies = (string?)AppContext.GetData("TRUSTED_PLATFORM_ASSEMBLIES");
        Assert.False(string.IsNullOrWhiteSpace(trustedPlatformAssemblies));
        MetadataReference[] references = trustedPlatformAssemblies!
            .Split(Path.PathSeparator)
            .Select(p => (MetadataReference)MetadataReference.CreateFromFile(p))
            .ToArray();

        CSharpCompilation compilation = CSharpCompilation.Create(
            "TweenBindingDiagnosticTest",
            trees,
            references,
            new CSharpCompilationOptions(OutputKind.DynamicallyLinkedLibrary));

        GeneratorDriver driver = CSharpGeneratorDriver.Create(new TweenBindingGenerator());
        driver = driver.RunGeneratorsAndUpdateCompilation(compilation, out _, out _);

        return driver.GetRunResult().Diagnostics
            .Where(d => d.Id == "ACACIA_TWEEN_001")
            .ToImmutableArray();
    }

    [Fact]
    public void Diagnostic_Of_NonFloatField_FailsBuild()
    {
        const string source = @"
using Acacia.Engine.Tweening;
public struct Bad { public int Length; }
public static class Site
{
    public static TweenBinding S = TweenBinding.Of<Bad>(b => b.Length);
}
";
        var diagnostics = RunTweenGenerator(source);
        Diagnostic d = Assert.Single(diagnostics);
        Assert.Equal("ACACIA_TWEEN_001", d.Id);
        Assert.Equal(DiagnosticSeverity.Error, d.Severity);
        Assert.Contains("Length", d.GetMessage());
        Assert.Contains("float", d.GetMessage());
    }

    [Fact]
    public void Diagnostic_OfColor_NonVec4Field_FailsBuild()
    {
        const string source = @"
using System.Numerics;
using Acacia.Engine.Tweening;
public struct BadC { public Vector3 NotAColor; }
public static class Site
{
    public static TweenBinding S = TweenBinding.OfColor<BadC>(b => b.NotAColor);
}
";
        var diagnostics = RunTweenGenerator(source);
        Diagnostic d = Assert.Single(diagnostics);
        Assert.Equal("ACACIA_TWEEN_001", d.Id);
        Assert.Equal(DiagnosticSeverity.Error, d.Severity);
        Assert.Contains("NotAColor", d.GetMessage());
        Assert.Contains("Vector4", d.GetMessage());
    }

    [Fact]
    public void Diagnostic_Of_FloatField_Succeeds()
    {
        const string source = @"
using Acacia.Engine.Tweening;
public struct H { public float Value; }
public static class Site
{
    public static TweenBinding S = TweenBinding.Of<H>(h => h.Value);
}
";
        var diagnostics = RunTweenGenerator(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void Diagnostic_OfColor_Vec4Field_Succeeds()
    {
        const string source = @"
using System.Numerics;
using Acacia.Engine.Tweening;
public struct C { public Vector4 Color; }
public static class Site
{
    public static TweenBinding S = TweenBinding.OfColor<C>(c => c.Color);
}
";
        var diagnostics = RunTweenGenerator(source);
        Assert.Empty(diagnostics);
    }

    [Fact]
    public void Diagnostic_UnrelatedInvocation_NotFlagged()
    {
        // Make sure we do not chase invocations that happen to be named "Of".
        const string source = @"
namespace Other
{
    public static class Helper
    {
        public static int Of<T>() => 0;
    }
    public static class Caller
    {
        public static int X = Helper.Of<int>();
    }
}
";
        var diagnostics = RunTweenGenerator(source);
        Assert.Empty(diagnostics);
    }
}
