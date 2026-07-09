using System.Globalization;
using System.Text;

namespace Acacia.Weaver.Passes;

/// <summary>
/// Reproduces the source generator's per-assembly module-facade namespace
/// formula so an IL-synthesized facade lands in the exact namespace the entry
/// assembly's source generator scans for.
/// </summary>
/// <remarks>
/// This is a hand-mirror of
/// <c>BehaviourRegistrationGenerator.ModuleFacadeNamespace</c> /
/// <c>SanitizeNamespaceSegment</c>. The two must stay identical: the entry's
/// <c>FindGeneratedModuleFacade</c> walks
/// <c>Acacia.Generated.Modules.*</c> for a public <c>AcaciaGeneratedModule</c>,
/// and the namespace-hash suffix is what keeps two referenced libraries from
/// colliding (CS0433). Parity is pinned by
/// <c>WeaverTests.ImportFacadeNamespace_matches_source_generator_formula</c>.
/// </remarks>
internal static class ImportFacadeNaming
{
    /// <summary>Root namespace every module facade lives under.</summary>
    public const string RootNamespace = "Acacia.Generated.Modules";

    /// <summary>The single public facade type name.</summary>
    public const string TypeName = "AcaciaGeneratedModule";

    /// <summary>
    /// The unique per-assembly namespace for <paramref name="assemblyName"/>'s
    /// facade: <c>Acacia.Generated.Modules.{sanitized}_{hashSuffix}</c>.
    /// </summary>
    public static string Namespace(string? assemblyName)
    {
        string name = string.IsNullOrEmpty(assemblyName) ? "GameAssembly" : assemblyName!;
        ulong hash = XxHash64.Hash(Encoding.UTF8.GetBytes(name));
        string suffix = ((uint)hash).ToString("x8", CultureInfo.InvariantCulture);
        return $"{RootNamespace}.{SanitizeNamespaceSegment(name)}_{suffix}";
    }

    private static string SanitizeNamespaceSegment(string value)
    {
        StringBuilder sb = new StringBuilder(value.Length);
        foreach (char c in value)
        {
            sb.Append(char.IsLetterOrDigit(c) || c == '_' ? c : '_');
        }
        if (sb.Length == 0 || char.IsDigit(sb[0]))
        {
            sb.Insert(0, '_');
        }
        return sb.ToString();
    }
}
