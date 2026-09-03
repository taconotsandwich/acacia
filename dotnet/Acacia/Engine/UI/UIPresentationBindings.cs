using System.Buffers;
using System.Text;
using Acacia.Engine.Serialization;

namespace Acacia.Engine.UI;

/// <summary>
/// One value a binding slot carries.
///
/// <see cref="Kind"/> says which payload is the value; the others are zero. A
/// slot nothing has been committed into reads back as
/// <see cref="UiBindingValueKind.None"/>, and a slot the document compiled for
/// collection keys reads back as <see cref="UiBindingValueKind.Keys"/>: this
/// surface names that slot but does not carry its value, because nothing here
/// selects records by key.
/// </summary>
public readonly record struct UiBindingValue
{
    private readonly bool _boolean;
    private readonly long _integer;
    private readonly double _number;
    private readonly string? _text;
    private readonly AssetId _asset;

    private UiBindingValue(
        UiBindingValueKind kind,
        bool boolean = false,
        long integer = 0,
        double number = 0,
        string? text = null,
        AssetId asset = default)
    {
        Kind = kind;
        _boolean = boolean;
        _integer = integer;
        _number = number;
        _text = text;
        _asset = asset;
    }

    /// <summary>Which payload this value carries.</summary>
    public UiBindingValueKind Kind { get; }

    /// <summary>The state a boolean value carries.</summary>
    public bool Boolean => _boolean;

    /// <summary>The whole number an integer value carries.</summary>
    public long Integer => _integer;

    /// <summary>The real number a number value carries.</summary>
    public double Number => _number;

    /// <summary>The text a text value carries.</summary>
    public string Text => _text ?? string.Empty;

    /// <summary>The asset an asset value carries.</summary>
    public AssetId Asset => _asset;

    /// <summary>A true or false state.</summary>
    public static UiBindingValue From(bool value) =>
        new(UiBindingValueKind.Boolean, boolean: value);

    /// <summary>A whole number, such as a selected position.</summary>
    public static UiBindingValue From(long value) =>
        new(UiBindingValueKind.Integer, integer: value);

    /// <summary>A real number, such as a slider's value.</summary>
    public static UiBindingValue From(double value) =>
        new(UiBindingValueKind.Number, number: value);

    /// <summary>Text.</summary>
    public static UiBindingValue From(string value)
    {
        ArgumentNullException.ThrowIfNull(value);
        return new UiBindingValue(UiBindingValueKind.Text, text: value);
    }

    /// <summary>An asset, such as an image source.</summary>
    public static UiBindingValue From(AssetId value) =>
        new(UiBindingValueKind.Asset, asset: value);

    /// <summary>A slot carrying collection keys, which is named, not carried.</summary>
    internal static UiBindingValue Keys => new(UiBindingValueKind.Keys);
}

/// <summary>One value written into one binding slot.</summary>
/// <param name="Binding">The authored binding name the document declares.</param>
/// <param name="Value">The value to write into that slot.</param>
public readonly record struct UiBindingWrite(string Binding, UiBindingValue Value);

/// <summary>
/// The binding slots of a mounted document, addressed by the authored name the
/// document was compiled against.
///
/// A slot is a name, not an element: one write drives every element that bound
/// the name. Updates land as one transaction, so a batch one update refuses
/// leaves the document exactly as it was, and a slot holds what was last
/// committed into it — driving an element through the element surface changes
/// that element, not the slot it was bound through.
/// </summary>
public sealed partial class UiPresentation
{
    private const string ReadBindingFailed = "Failed to read UI binding";
    private const string ApplyBindingsFailed = "Failed to apply UI bindings";

    /// <summary>
    /// Read what one binding slot holds. A document that declares no such slot
    /// answers <c>false</c>; a slot nothing has written answers <c>true</c>
    /// with <see cref="UiBindingValueKind.None"/>, which is a different answer
    /// from an empty text.
    /// </summary>
    public unsafe bool TryGetBinding(string binding, out UiBindingValue value)
    {
        byte[] nameBytes = EncodeRequired(binding, nameof(binding));
        EntityGuards.EnsureAlive(_canvas.Inner);
        value = default;
        FfiUiBindingValue held = default;
        fixed (byte* namePtr = nameBytes)
        {
            StatusCode probe = NativeMethods.acacia_ui_bindings_read(
                _canvas.Inner,
                (nint)namePtr,
                nameBytes.Length,
                (nint)(&held),
                IntPtr.Zero,
                0);
            if (!HandleFacetStatus(probe, ReadBindingFailed))
                return false;
            if (held.Kind != (byte)UiBindingValueKind.Text || held.TextLen <= 0)
            {
                value = Decode(held, string.Empty);
                return true;
            }
            int length = held.TextLen;
            byte[] buffer = ArrayPool<byte>.Shared.Rent(length);
            try
            {
                StatusCode status;
                fixed (byte* textPtr = buffer)
                {
                    status = NativeMethods.acacia_ui_bindings_read(
                        _canvas.Inner,
                        (nint)namePtr,
                        nameBytes.Length,
                        (nint)(&held),
                        (nint)textPtr,
                        length);
                }
                if (!HandleFacetStatus(status, ReadBindingFailed))
                    return false;
                if (held.TextLen > length)
                    throw new InvalidOperationException("Native UI binding text grew between the two reads.");
                value = Decode(held, Encoding.UTF8.GetString(buffer, 0, held.TextLen));
                return true;
            }
            finally
            {
                ArrayPool<byte>.Shared.Return(buffer);
            }
        }
    }

    /// <summary>
    /// Write one value into one binding slot. One update is one transaction, so
    /// this refuses exactly what a batch holding it alone would refuse.
    /// </summary>
    public bool TrySetBinding(string binding, UiBindingValue value)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(binding);
        RequireWritable(value, nameof(value));
        return TryApplyBindings([new UiBindingWrite(binding, value)]);
    }

    /// <summary>
    /// Apply every update as one transaction. Each one is checked against the
    /// mounted document before any is applied, so a batch one update refuses
    /// changes nothing at all and answers <c>false</c>. Naming one slot twice
    /// commits the last value written to it.
    /// </summary>
    public unsafe bool TryApplyBindings(IReadOnlyList<UiBindingWrite> updates)
    {
        ArgumentNullException.ThrowIfNull(updates);
        int count = updates.Count;
        for (int i = 0; i < count; i++)
        {
            ArgumentException.ThrowIfNullOrWhiteSpace(updates[i].Binding, nameof(updates));
            RequireWritable(updates[i].Value, nameof(updates));
        }
        EntityGuards.EnsureAlive(_canvas.Inner);
        if (count == 0)
            return true;

        int total = 0;
        for (int i = 0; i < count; i++)
            total += Encoding.UTF8.GetByteCount(updates[i].Binding) + TextLength(updates[i].Value);

        // One buffer holds every name and text, so the whole batch is pinned
        // once and each record points into it.
        byte[] blob = ArrayPool<byte>.Shared.Rent(total);
        var records = new FfiUiBindingWrite[count];
        try
        {
            fixed (byte* bytes = blob)
            {
                int offset = 0;
                for (int i = 0; i < count; i++)
                {
                    UiBindingWrite update = updates[i];
                    int nameAt = offset;
                    int nameLength = Encoding.UTF8.GetBytes(update.Binding, blob.AsSpan(offset));
                    offset += nameLength;
                    int textAt = offset;
                    int textLength = update.Value.Kind == UiBindingValueKind.Text
                        ? Encoding.UTF8.GetBytes(update.Value.Text, blob.AsSpan(offset))
                        : 0;
                    offset += textLength;
                    records[i] = Describe(
                        update.Value,
                        bytes + nameAt,
                        nameLength,
                        bytes + textAt,
                        textLength);
                }
                fixed (FfiUiBindingWrite* first = records)
                {
                    StatusCode status = NativeMethods.acacia_ui_bindings_apply(
                        _canvas.Inner,
                        (nint)first,
                        count);
                    return HandleFacetStatus(status, ApplyBindingsFailed);
                }
            }
        }
        finally
        {
            ArrayPool<byte>.Shared.Return(blob);
        }
    }

    /// <summary>How many bytes a value's text occupies, which is none unless it is text.</summary>
    private static int TextLength(UiBindingValue value) =>
        value.Kind == UiBindingValueKind.Text ? Encoding.UTF8.GetByteCount(value.Text) : 0;

    /// <summary>
    /// Check that a value is one this surface can write at all. A kind it
    /// cannot carry is a call that should not have been made, not an answer the
    /// document gives.
    /// </summary>
    private static void RequireWritable(UiBindingValue value, string parameterName)
    {
        switch (value.Kind)
        {
            case UiBindingValueKind.Boolean:
            case UiBindingValueKind.Integer:
            case UiBindingValueKind.Text:
            case UiBindingValueKind.Asset:
                return;
            case UiBindingValueKind.Number:
                if (!double.IsFinite(value.Number))
                    throw new ArgumentOutOfRangeException(parameterName, "UI binding numbers must be finite.");
                return;
            default:
                throw new ArgumentException(
                    $"A {value.Kind} binding value cannot be written through this surface.",
                    parameterName);
        }
    }

    /// <summary>Spell one value as the record the runtime reads.</summary>
    private static unsafe FfiUiBindingWrite Describe(
        UiBindingValue value,
        byte* name,
        int nameLength,
        byte* text,
        int textLength)
    {
        FfiUiBindingWrite record = default;
        record.NamePtr = (nint)name;
        record.NameLen = nameLength;
        record.Kind = (byte)value.Kind;
        switch (value.Kind)
        {
            case UiBindingValueKind.Boolean:
                record.Boolean = value.Boolean ? (byte)1 : (byte)0;
                break;
            case UiBindingValueKind.Integer:
                record.Integer = value.Integer;
                break;
            case UiBindingValueKind.Number:
                record.Number = value.Number;
                break;
            case UiBindingValueKind.Text:
                record.TextPtr = (nint)text;
                record.TextLen = textLength;
                break;
            case UiBindingValueKind.Asset:
                UuidConvert.ToBigEndian(value.Asset.Value, record.Asset);
                break;
        }
        return record;
    }

    /// <summary>Read one value back out of the record the runtime wrote.</summary>
    private static unsafe UiBindingValue Decode(FfiUiBindingValue held, string text)
    {
        if (held.Boolean > 1)
            throw new InvalidOperationException($"{ReadBindingFailed}: the runtime returned an invalid boolean value.");
        return (UiBindingValueKind)held.Kind switch
        {
            UiBindingValueKind.None => default,
            UiBindingValueKind.Boolean => UiBindingValue.From(held.Boolean != 0),
            UiBindingValueKind.Integer => UiBindingValue.From(held.Integer),
            UiBindingValueKind.Number => UiBindingValue.From(held.Number),
            UiBindingValueKind.Text => UiBindingValue.From(text),
            UiBindingValueKind.Asset => UiBindingValue.From(new AssetId(UuidConvert.FromBigEndian(held.Asset))),
            UiBindingValueKind.Keys => UiBindingValue.Keys,
            _ => throw new InvalidOperationException($"{ReadBindingFailed}: the runtime returned an unknown value kind."),
        };
    }
}
