using System.Linq;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

/// <summary>
/// Injects the <c>[assembly: AcaciaWeaved(version)]</c> marker.
/// </summary>
/// <remarks>
/// The marker doubles as the idempotency signal (see <see cref="MarkerFullName"/>),
/// so this pass assumes the driver already established the assembly is not woven.
/// The attribute type lives in <c>Acacia.Engine</c>. For a game assembly (the
/// common case) the engine is a referenced assembly, so the constructor is
/// imported from the resolved engine reference. When the engine assembly weaves
/// <em>itself</em> at engine-build time, the marker type is defined in the very
/// module being rewritten and there is no external engine reference to resolve;
/// the in-module definition is then used directly. See
/// <see cref="ResolveMarkerConstructor"/>.
/// </remarks>
public sealed class MarkerPass : IWeaverPass
{
    /// <summary>Full name of the marker attribute type.</summary>
    public const string MarkerFullName = ManagedTypeNames.AcaciaWeavedAttribute;

    private const string EngineAssemblyName = "Acacia.Engine";

    public string Name => "marker";

    /// <summary>
    /// True if <paramref name="assembly"/> already carries the weave marker.
    /// </summary>
    public static bool IsWoven(AssemblyDefinition assembly) => TryGetVersion(assembly, out _);

    /// <summary>
    /// Reads the marker version from an already-woven assembly.
    /// </summary>
    public static bool TryGetVersion(AssemblyDefinition assembly, out int version)
    {
        foreach (var attribute in assembly.CustomAttributes)
        {
            if (attribute.AttributeType.FullName != MarkerFullName)
            {
                continue;
            }

            if (attribute.HasConstructorArguments &&
                attribute.ConstructorArguments[0].Value is int stored)
            {
                version = stored;
            }
            else
            {
                version = 0;
            }

            return true;
        }

        version = 0;
        return false;
    }

    public bool Apply(WeaveContext context)
    {
        var module = context.Module;
        var constructor = ResolveMarkerConstructor(module);
        var marker = new CustomAttribute(constructor);
        marker.ConstructorArguments.Add(
            new CustomAttributeArgument(module.TypeSystem.Int32, context.WeaverVersion));
        module.Assembly.CustomAttributes.Add(marker);
        return true;
    }

    /// <summary>
    /// Resolve the marker attribute's single-argument constructor as a reference
    /// usable from <paramref name="module"/>.
    /// </summary>
    /// <remarks>
    /// Two shapes are handled:
    /// <list type="bullet">
    /// <item><description>
    /// <b>Engine assembly weaving itself.</b> The engine is an AcaciaScript-family
    /// assembly like any game assembly and is woven at engine-build time. Its
    /// module <em>defines</em> the marker type, and the engine does not reference
    /// itself, so there is no external <c>Acacia.Engine</c> reference to resolve.
    /// The in-module definition is returned directly (no import needed).
    /// </description></item>
    /// <item><description>
    /// <b>Game assembly.</b> The marker type lives in the referenced
    /// <c>Acacia.Engine</c> implementation assembly; its constructor is resolved
    /// from that reference and imported into the target module.
    /// </description></item>
    /// </list>
    /// Idempotency detection (<see cref="TryGetVersion"/>) is unaffected by which
    /// shape applies: it keys on the attribute type's full name, which is
    /// <see cref="MarkerFullName"/> whether the type is local or imported.
    /// </remarks>
    private static MethodReference ResolveMarkerConstructor(ModuleDefinition module)
    {
        // Self-defined case: the module being woven itself defines the marker
        // type (the engine assembly). Use it directly — a same-module constructor
        // needs no import, and no external engine reference exists to resolve.
        var localMarker = module.GetType(MarkerFullName);
        if (localMarker is not null)
        {
            return SingleArgumentConstructor(localMarker);
        }

        var engineReference = module.AssemblyReferences
            .FirstOrDefault(reference => reference.Name == EngineAssemblyName);
        if (engineReference is null)
        {
            throw new WeaverException(
                $"target assembly '{module.Assembly.Name.Name}' neither defines nor references " +
                $"'{MarkerFullName}' (no '{EngineAssemblyName}' reference); the weave marker type " +
                "cannot be located. Every Acacia game assembly must reference the engine.");
        }

        AssemblyDefinition engineAssembly;
        try
        {
            engineAssembly = module.AssemblyResolver.Resolve(engineReference);
        }
        catch (AssemblyResolutionException ex)
        {
            throw new WeaverException(
                $"could not resolve '{EngineAssemblyName}' from the supplied reference paths; " +
                "the weaver needs the engine implementation assembly to import the marker type.",
                ex);
        }

        var markerType = engineAssembly.MainModule.GetType(MarkerFullName)
            ?? throw new WeaverException(
                $"'{EngineAssemblyName}' does not define '{MarkerFullName}'; the referenced " +
                "engine assembly predates the IL weaver.");

        return module.ImportReference(SingleArgumentConstructor(markerType));
    }

    private static MethodDefinition SingleArgumentConstructor(TypeDefinition markerType) =>
        markerType.Methods
            .FirstOrDefault(method => method.IsConstructor && method.Parameters.Count == 1)
        ?? throw new WeaverException(
            $"'{MarkerFullName}' has no single-argument constructor to invoke.");
}
