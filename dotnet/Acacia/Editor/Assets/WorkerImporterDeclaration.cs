using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace Acacia.Editor.Assets;

internal sealed record WorkerImporterDeclaration(
    int Handle,
    string Id,
    string AlgorithmVersion,
    string Package,
    IReadOnlyList<string> Extensions,
    string Stage
);
