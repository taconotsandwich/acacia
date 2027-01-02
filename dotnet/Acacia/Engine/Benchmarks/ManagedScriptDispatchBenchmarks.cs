using System.Buffers.Binary;
using System.Text;
using Acacia.Engine.CompilerServices;
using Acacia.Engine.UI;
using BenchmarkDotNet.Attributes;

namespace Acacia.Engine.Benchmarks;

[MemoryDiagnoser]
public class ManagedScriptDispatchBenchmarks
{
    private DispatchFixture _small = null!;
    private DispatchFixture _large = null!;
    private DispatchFixture _ui = null!;
    private ulong _listener;

    [GlobalSetup]
    public void Setup()
    {
        BenchmarkFixture sample = BenchmarkSamples.Require("sample-core");
        ulong sampleSeed = sample.WorkloadSeed("sample-core");
        // No engine library is loaded here to open and close the overlay each dispatch runs in.
        ScriptDispatchPacket.OverlayBeginForTests = static () => { };
        ScriptDispatchPacket.OverlayEndForTests = static () => { };
        ScriptOwnerCache.EvictAll();
        _small = DispatchFixture.Create(1_024, sampleSeed);
        _large = DispatchFixture.Create(8_192, sampleSeed);
        _listener = MarshalHelper.AllocTarget(new UIListener(static evt => evt.PreventDefault()));
        _ui = DispatchFixture.CreateUI(_listener);
        if (_ui.DispatchUI() != 1)
            throw new InvalidOperationException("The benchmark listener must cancel its click.");
    }

    [GlobalCleanup]
    public void Cleanup()
    {
        _small.Dispose();
        _large.Dispose();
        _ui.Dispose();
        MarshalHelper.Free(_listener);
        ScriptOwnerCache.EvictAll();
        ScriptDispatchPacket.OverlayBeginForTests = null;
        ScriptDispatchPacket.OverlayEndForTests = null;
    }

    [Benchmark(Description = "scripting-cs.dispatch-update.1024")]
    public uint DispatchManagedUpdate1024() => _small.Dispatch();

    [Benchmark(Description = "scripting-cs.dispatch-update.8192")]
    public uint DispatchManagedUpdate8192() => _large.Dispatch();

    [Benchmark(Description = "scripting-cs.ui-dispatch.single")]
    public uint DispatchSingleUIEvent() => _ui.DispatchUI();

    private sealed class DispatchFixture
    {
        private readonly byte[] _request;
        private readonly byte[] _packet;
        private readonly ulong[] _handles;

        private DispatchFixture(byte[] request, byte[] packet, ulong[] handles)
        {
            _request = request;
            _packet = packet;
            _handles = handles;
        }

        internal static DispatchFixture Create(int scriptCount, ulong sampleSeed)
        {
            int entriesOffset = ScriptPacketWire.Align8(
                ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchPhaseSize
            );
            int usedBytes = checked(entriesOffset + scriptCount * ScriptPacketWire.DispatchPhaseEntrySize);
            var request = new byte[usedBytes];
            var packet = new byte[usedBytes];
            var handles = new ulong[scriptCount];
            uint sampleEpoch = unchecked((uint)(sampleSeed ^ (sampleSeed >> 32))) | 1U;
            ScriptPacketWire.WriteHeader(
                request,
                new ScriptPacketHeader(
                    ScriptPacketOpcode.DispatchPhase,
                    ScriptPacketFlags.None,
                    ScriptPacketStatus.Ok,
                    checked((uint)usedBytes),
                    0,
                    1,
                    ScriptPacketWire.HeaderSize,
                    checked((uint)entriesOffset),
                    checked((uint)(scriptCount * ScriptPacketWire.DispatchPhaseEntrySize)),
                    sampleEpoch,
                    0,
                    1
                )
            );
            ScriptPacketWire.WriteDispatchPhase(
                request.AsSpan(ScriptPacketWire.HeaderSize),
                new ScriptDispatchPhaseRecord(
                    ScriptDispatchPhase.Update,
                    checked((uint)entriesOffset),
                    checked((uint)scriptCount),
                    sampleEpoch,
                    1f / 60f
                )
            );
            ulong entityBase = 0x0000000100000001UL + (sampleSeed & 0x000000000000ffffUL);
            for (int index = 0; index < scriptCount; index++)
            {
                ulong handle = MarshalHelper.Alloc(new ManagedUpdateBenchmarkScript());
                handles[index] = handle;
                ScriptPacketWire.WriteDispatchPhaseEntry(
                    request.AsSpan(
                        entriesOffset + index * ScriptPacketWire.DispatchPhaseEntrySize,
                        ScriptPacketWire.DispatchPhaseEntrySize
                    ),
                    new ScriptDispatchPhaseEntry(
                        handle,
                        checked(entityBase + (ulong)index),
                        1,
                        ScriptDispatchEntryFlags.Invoke
                    )
                );
            }
            return new DispatchFixture(request, packet, handles);
        }

        internal static DispatchFixture CreateUI(ulong listener)
        {
            const int entries = ScriptPacketWire.HeaderSize + ScriptPacketWire.DispatchControlSize;
            byte[] encodedEvent = UIEventCodec.Write(new UIEvent("click", bubbles: true, cancelable: true));
            int length = 24 + encodedEvent.Length;
            int used = entries + 8 + ScriptPacketWire.Align8(length);
            var request = new byte[used];
            ScriptPacketWire.WriteHeader(
                request,
                new ScriptPacketHeader(
                    ScriptPacketOpcode.DispatchControl,
                    ScriptPacketFlags.None,
                    ScriptPacketStatus.Ok,
                    (uint)used,
                    0,
                    1,
                    ScriptPacketWire.HeaderSize,
                    entries,
                    (uint)(used - entries),
                    1,
                    0,
                    1
                )
            );
            ScriptPacketWire.WriteDispatchControl(
                request.AsSpan(ScriptPacketWire.HeaderSize),
                new ScriptDispatchControlRecord(ScriptDispatchControlKind.DispatchUIEvent, entries, 1, 1, 0)
            );
            var body = request.AsSpan(entries);
            BinaryPrimitives.WriteUInt32LittleEndian(body, (uint)length);
            BinaryPrimitives.WriteUInt32LittleEndian(body[12..], 1);
            BinaryPrimitives.WriteUInt64LittleEndian(body[16..], listener);
            encodedEvent.CopyTo(body[32..]);
            return new DispatchFixture(request, new byte[used], []);
        }

        internal unsafe uint Dispatch()
        {
            _request.CopyTo(_packet, 0);
            uint status;
            fixed (byte* packet = _packet)
                status = ScriptBridge.InvokeDispatchPacket((nint)packet, checked((uint)_packet.Length));
            if (status != (uint)ScriptPacketStatus.Ok)
                throw new InvalidOperationException(
                    $"The dispatch answered {(ScriptPacketStatus)status}: {AnsweredDetail()}"
                );
            return status;
        }

        private string AnsweredDetail()
        {
            int length = checked((int)ScriptPacketWire.ReadHeader(_packet).PayloadLength);
            return Encoding.UTF8.GetString(_packet.AsSpan(ScriptPacketWire.HeaderSize, length));
        }

        internal uint DispatchUI()
        {
            _ = Dispatch();
            return BinaryPrimitives.ReadUInt32LittleEndian(_packet.AsSpan(ScriptPacketWire.HeaderSize));
        }

        internal void Dispose()
        {
            foreach (ulong handle in _handles)
                MarshalHelper.Free(handle);
        }
    }

    private sealed class ManagedUpdateBenchmarkScript : AcaciaScript, IUpdate
    {
        private int _updates;

        public void Update() => _updates++;
    }
}
