// Acacia IL weaver command-line entry point.
//
// Rewrites one compiled game assembly so the native ECS blob becomes the
// authoritative field store. This skeleton injects the [AcaciaWeaved] marker
// (idempotent) and preserves the portable PDB; later stages add field-access
// rewriting passes behind the same driver.
//
// Compile-time weave (an assembly the source generator already processed):
//   Acacia.Weaver --assembly <path> [--references-file <path>] [--reference <path>]...
//   Acacia.Weaver --inspect --assembly <path>
//
// Import weave of a single prebuilt game library (adds the synthesized facade):
//   Acacia.Weaver --import --assembly <path> [--references-file <path>]
//
// Batch import weave of referenced prebuilt game libraries (the MSBuild path):
//   Acacia.Weaver --import-references --candidates-file <path> --cache-dir <dir>
//                 --originals-out <path> --wovens-out <path> [--references-file <path>]
//
// The build must fail loudly rather than ship an unwoven assembly, so any
// failure prints a single-line diagnostic to stderr and exits non-zero.

namespace Acacia.Weaver;

internal static class Program
{
    private static int Main(string[] args) => WeaverCli.Run(args);
}
