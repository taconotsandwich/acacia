namespace Fixture.Build;

/// <summary>
/// Placed in this namespace so the managed document reports the build processor
/// as <c>Fixture.Build.StripDebugSymbols</c>, the type name the Rust fixture's
/// build processor declaration carries.
/// </summary>
public sealed class StripDebugSymbols : global::Acacia.Editor.Build.BuildProcessor
{
}
