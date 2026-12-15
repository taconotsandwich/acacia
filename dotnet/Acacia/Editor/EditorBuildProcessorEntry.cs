using Acacia.Editor.Build;

namespace Acacia.Editor;

/// <summary>A build processor the generated declaration table lists.</summary>
internal sealed record EditorBuildProcessorEntry(Type ProcessorType, int Order, Func<BuildProcessor> Create);
