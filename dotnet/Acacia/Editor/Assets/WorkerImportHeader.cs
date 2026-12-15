using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;

namespace Acacia.Editor.Assets;

internal sealed record WorkerImportHeader(IReadOnlyList<WorkerImportOutput> Outputs);
