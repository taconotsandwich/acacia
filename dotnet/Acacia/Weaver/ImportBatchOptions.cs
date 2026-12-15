using System.Security.Cryptography;
using System.Text;
using Acacia.Weaver.Passes;
using Mono.Cecil;

namespace Acacia.Weaver;

/// <summary>
/// Inputs to a batch import weave (see <see cref="ImportBatch"/>).
/// </summary>
/// <param name="Candidates">
/// Prebuilt reference DLLs to consider (MSBuild <c>@(ReferencePath)</c> after a
/// coarse pre-filter). The batch itself applies the authoritative
/// qualification: references the engine, is not the engine, contains game script
/// or data types, and either needs weaving or already carries current shipped
/// metadata. An existing facade does not skip validation.
/// </param>
/// <param name="ReferencePaths">
/// The full <c>@(ReferencePath)</c> set, seeding the Cecil resolver so the base
/// chain, callback interfaces, and attributes of each candidate resolve.
/// </param>
/// <param name="CacheDir">
/// Per-project intermediate cache directory (under <c>obj</c>). Each qualifying
/// original is woven into
/// <c>{CacheDir}/v{Weaver.Version}-{contentHash}-{referenceHash}/{fileName}</c>;
/// the original is never mutated. Versioning the identity prevents an older
/// facade-only weave or one resolved against different dependencies from
/// masquerading as a current cache hit.
/// </param>
/// <param name="OriginalsOut">Plan file listing the originals that were retargeted.</param>
/// <param name="WovensOut">Plan file listing the parallel woven copies.</param>
/// <param name="MetadataOut">Plan file listing every accepted metadata input.</param>
public sealed record ImportBatchOptions(
    IReadOnlyList<string> Candidates,
    IReadOnlyList<string> ReferencePaths,
    string CacheDir,
    string OriginalsOut,
    string WovensOut,
    string MetadataOut
);
