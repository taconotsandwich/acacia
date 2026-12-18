using System.ComponentModel;
using System.Text.Json;
using Acacia.Engine.Input;

namespace Acacia.Engine.CompilerServices;

[EditorBrowsable(EditorBrowsableState.Never)]
[NoRustTwin("Generated or woven code calls this; Rust has no generator or weaver.")]
public static partial class InputProviderRegistration
{
    internal static void Register<T>(Func<T> factory)
        where T : InputDeviceProvider
    {
        ArgumentNullException.ThrowIfNull(factory);
        InputProviderRuntime.Register(typeof(T), () => factory());
    }

    private static readonly List<byte[]> PendingLayouts = new();

    public static void AddLayout(ReadOnlySpan<byte> schema) => PendingLayouts.Add(schema.ToArray());

    public static void FinishRegistration()
    {
        if (InputProviderRuntime.IsActive)
            ApplyLayouts();
    }

    public static unsafe void ApplyLayouts()
    {
        if (PendingLayouts.Count == 0)
            return;
        using var stream = new MemoryStream();
        using (var writer = new Utf8JsonWriter(stream))
        {
            writer.WriteStartArray();
            foreach (byte[] schema in PendingLayouts)
                writer.WriteRawValue(schema);
            writer.WriteEndArray();
        }
        byte[] bytes = stream.ToArray();
        StatusCode status;
        fixed (byte* ptr = bytes)
            status = NativeMethods.acacia_input_provider_layouts((IntPtr)ptr, bytes.Length);
        PendingLayouts.Clear();
        if (status != StatusCode.Ok)
            throw new InvalidOperationException(NativeErrors.Describe("Input provider layouts could not load", status));
    }

    public static InputControlPath Control(ReadOnlySpan<byte> path) => new(InputNames.Parse(1, path));

    public static InputDeviceLayout Layout(ReadOnlySpan<byte> name) => new(InputNames.Parse(2, name));

    internal static void ClearLayouts() => PendingLayouts.Clear();
}
