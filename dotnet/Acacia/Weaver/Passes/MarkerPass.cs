using System.Linq;
using Mono.Cecil;

namespace Acacia.Weaver.Passes;

/// <summary>
/// Injects the <c>[assembly: AcaciaWeaved(version)]</c> marker.
/// </summary>
/// <remarks>
/// The marker doubles as the idempotency signal (see <see cref="MarkerFullName"/>),
/// so this pass assumes the driver already established the assembly is not woven.
/// The attribute type lives in <c>Acacia.Engine</c>, which every game assembly
/// references, so the constructor is imported from the resolved engine assembly
/// rather than synthesized into the target.
/// </remarks>
public sealed class MarkerPass : IWeaverPass
{
    /// <summary>Full name of the marker attribute type.</summary>
    public const string MarkerFullName = "Acacia.Engine.AcaciaWeavedAttribute";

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
        var engineReference = module.AssemblyReferences
            .FirstOrDefault(reference => reference.Name == EngineAssemblyName);
        if (engineReference is null)
        {
            throw new WeaverException(
                $"target assembly '{module.Assembly.Name.Name}' does not reference " +
                $"'{EngineAssemblyName}'; the weave marker type cannot be located. Every " +
                "Acacia game assembly must reference the engine.");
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

        var constructor = markerType.Methods
            .FirstOrDefault(method => method.IsConstructor && method.Parameters.Count == 1)
            ?? throw new WeaverException(
                $"'{MarkerFullName}' has no single-argument constructor to invoke.");

        var importedConstructor = module.ImportReference(constructor);
        var marker = new CustomAttribute(importedConstructor);
        marker.ConstructorArguments.Add(
            new CustomAttributeArgument(module.TypeSystem.Int32, context.WeaverVersion));
        module.Assembly.CustomAttributes.Add(marker);
        return true;
    }
}
