#nullable enable
using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.Mathematics;

namespace Acacia.Engine.Rendering;

/// <summary>
/// Builder through which a script render feature declares its per-camera passes.
/// Commands are encoded into a versioned binary buffer and recorded natively
/// into the render graph.
/// </summary>
public sealed class AcaciaRenderPasses
{
    internal const ushort FormatVersion = 0;
    internal const int MaxPassBufferBytes = 1024 * 1024;
    internal const int MaxCommandCount = 1024;
    private const int MaxStringBytes = 256;

    private const ushort CmdClearTarget = 1;
    private const ushort CmdBlit = 2;
    private const ushort CmdBlur = 3;
    private const ushort CmdDrawMaterialPass = 4;

    private readonly List<object> _commands = new();

    public AcaciaRenderPasses() { }

    public int Count => _commands.Count;

    public bool IsEmpty => _commands.Count == 0;

    public AcaciaRenderPasses ClearTarget(ClearTargetPass pass)
    {
        ArgumentNullException.ThrowIfNull(pass);
        _commands.Add(pass);
        return this;
    }

    public AcaciaRenderPasses Blit(BlitPass pass)
    {
        ArgumentNullException.ThrowIfNull(pass);
        _commands.Add(pass);
        return this;
    }

    public AcaciaRenderPasses Blur(BlurPass pass)
    {
        ArgumentNullException.ThrowIfNull(pass);
        _commands.Add(pass);
        return this;
    }

    public AcaciaRenderPasses DrawMaterialPass(DrawMaterialPass pass)
    {
        ArgumentNullException.ThrowIfNull(pass);
        _commands.Add(pass);
        return this;
    }

    public void Clear() => _commands.Clear();

    internal byte[] ToBytes()
    {
        if (_commands.Count > MaxCommandCount)
            throw new InvalidOperationException($"Pass count {_commands.Count} exceeds maximum {MaxCommandCount}.");

        using var stream = new MemoryStream(12 + _commands.Count * 32);
        stream.Write("ARPB"u8);
        WriteU16(stream, FormatVersion);
        WriteU16(stream, 0);
        WriteU32(stream, (uint)_commands.Count);

        using var payload = new MemoryStream(64);
        foreach (object command in _commands)
        {
            payload.SetLength(0);
            ushort tag;
            switch (command)
            {
                case ClearTargetPass clear:
                    ValidateTarget(clear.Target);
                    ValidateColor(clear.Color);
                    WriteString(payload, clear.Name);
                    WriteTarget(payload, clear.Target);
                    WriteColor(payload, clear.Color);
                    payload.WriteByte(clear.ClearDepth ? (byte)1 : (byte)0);
                    tag = CmdClearTarget;
                    break;
                case BlitPass blit:
                    ValidateTarget(blit.Source);
                    ValidateTarget(blit.Destination);
                    if (blit.Source == blit.Destination)
                        throw new InvalidOperationException(
                            $"BlitPass source and destination cannot both resolve to '{blit.Source}'."
                        );
                    ValidateColor(blit.Tint);
                    WriteString(payload, blit.Name);
                    WriteTarget(payload, blit.Source);
                    WriteTarget(payload, blit.Destination);
                    WriteColor(payload, blit.Tint);
                    payload.WriteByte(blit.PublishSceneColor ? (byte)1 : (byte)0);
                    tag = CmdBlit;
                    break;
                case BlurPass blur:
                    ValidateTarget(blur.Source);
                    ValidateTarget(blur.Destination);
                    if (blur.Source == blur.Destination)
                        throw new InvalidOperationException(
                            $"BlurPass source and destination cannot both resolve to '{blur.Source}'."
                        );
                    if (!float.IsFinite(blur.Sigma) || blur.Sigma < 0.0f)
                        throw new ArgumentOutOfRangeException(
                            nameof(blur.Sigma),
                            blur.Sigma,
                            "BlurPass.Sigma must be finite and non-negative."
                        );
                    WriteString(payload, blur.Name);
                    WriteTarget(payload, blur.Source);
                    WriteTarget(payload, blur.Destination);
                    WriteF32(payload, blur.Sigma);
                    payload.WriteByte(blur.PublishSceneColor ? (byte)1 : (byte)0);
                    tag = CmdBlur;
                    break;
                case DrawMaterialPass draw:
                    ValidateTarget(draw.Destination);
                    if (draw.Depth is { } depth)
                        ValidateTarget(depth);
                    WriteString(payload, draw.Name);
                    WriteString(payload, draw.Tag.Name);
                    WriteTarget(payload, draw.Destination);
                    if (draw.Depth is { } depthTarget)
                    {
                        payload.WriteByte(1);
                        WriteTarget(payload, depthTarget);
                    }
                    else
                    {
                        payload.WriteByte(0);
                    }
                    if (draw.CullingMask is { } mask)
                    {
                        payload.WriteByte(1);
                        WriteU32(payload, mask);
                    }
                    else
                    {
                        payload.WriteByte(0);
                    }
                    tag = CmdDrawMaterialPass;
                    break;
                default:
                    throw new InvalidOperationException($"Unsupported pass descriptor type '{command.GetType()}'.");
            }

            WriteU16(stream, tag);
            WriteU32(stream, checked((uint)payload.Length));
            payload.Position = 0;
            payload.CopyTo(stream);
            if (stream.Length > MaxPassBufferBytes)
                throw new InvalidOperationException(
                    $"Encoded pass buffer exceeds maximum size of {MaxPassBufferBytes} bytes."
                );
        }

        return stream.ToArray();
    }

    private static void ValidateTarget(AcaciaRenderTarget target)
    {
        if (
            !target.IsBuiltIn
            && (string.IsNullOrWhiteSpace(target.Name) || Encoding.UTF8.GetByteCount(target.Name) > MaxStringBytes)
        )
            throw new ArgumentException($"Render target name '{target.Name}' is invalid.", nameof(target));
    }

    private static void ValidateColor(Color color)
    {
        if (
            !float.IsFinite(color.R)
            || !float.IsFinite(color.G)
            || !float.IsFinite(color.B)
            || !float.IsFinite(color.A)
        )
            throw new ArgumentException("Color components must all be finite.", nameof(color));
    }

    private static void WriteTarget(Stream stream, AcaciaRenderTarget target)
    {
        stream.WriteByte(target.Tag);
        if (!target.IsBuiltIn)
            WriteString(stream, target.Name);
    }

    private static void WriteString(Stream stream, string value)
    {
        byte[] bytes = string.IsNullOrEmpty(value) ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(value);
        if (bytes.Length > MaxStringBytes)
            throw new ArgumentException($"Pass buffer string exceeds maximum {MaxStringBytes} UTF-8 bytes.");
        WriteU32(stream, (uint)bytes.Length);
        if (bytes.Length > 0)
            stream.Write(bytes, 0, bytes.Length);
    }

    private static void WriteColor(Stream stream, Color color)
    {
        WriteF32(stream, color.R);
        WriteF32(stream, color.G);
        WriteF32(stream, color.B);
        WriteF32(stream, color.A);
    }

    private static void WriteU16(Stream stream, ushort value)
    {
        Span<byte> buf = stackalloc byte[2];
        BinaryPrimitives.WriteUInt16LittleEndian(buf, value);
        stream.Write(buf);
    }

    private static void WriteU32(Stream stream, uint value)
    {
        Span<byte> buf = stackalloc byte[4];
        BinaryPrimitives.WriteUInt32LittleEndian(buf, value);
        stream.Write(buf);
    }

    private static void WriteF32(Stream stream, float value)
    {
        Span<byte> buf = stackalloc byte[4];
        BinaryPrimitives.WriteSingleLittleEndian(buf, value);
        stream.Write(buf);
    }
}
