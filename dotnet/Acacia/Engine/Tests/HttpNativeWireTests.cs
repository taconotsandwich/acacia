using System.Buffers.Binary;
using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using Acacia.Engine.Http;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed class HttpNativeWireTests
{
    [Fact]
    public void RequestFrame_DecodesRepeatedHeadersBodyAndTarget()
    {
        byte[] frame = CreateRequestFrame();
        HttpBackendRequest request = HttpNativeWire.DecodeRequest(
            frame,
            expectedGeneration: 9,
            expectedRequestId: 17,
            new HttpServerOptions { Host = "127.0.0.1" }
        );

        Assert.Equal("POST", request.Method);
        Assert.Equal(HttpBackendExecution.Service, request.Execution);
        Assert.Equal("/players/player-7", request.Path);
        Assert.Equal("?tag=one", request.QueryString);
        Assert.Equal("127.0.0.1:43100", request.RemoteAddress);
        Assert.Equal(2750UL, request.RemainingTimeoutMilliseconds);
        Assert.Equal(new[] { "one", "two" }, request.Headers["x-test"]);
        Assert.Equal("payload", Encoding.UTF8.GetString(request.Body.Span));
        Assert.Throws<InvalidDataException>(() =>
            HttpNativeWire.DecodeRequest(
                frame,
                expectedGeneration: 10,
                expectedRequestId: 17,
                new HttpServerOptions { Host = "127.0.0.1" }
            )
        );
    }

    [Fact]
    public void RequestFrame_OfAnotherVersionIsRefused()
    {
        byte[] frame = CreateRequestFrame();
        const ushort unsupported = HttpNativeWire.Version + 1;
        BinaryPrimitives.WriteUInt16LittleEndian(frame.AsSpan(4, 2), unsupported);

        var error = Assert.Throws<InvalidDataException>(() =>
            HttpNativeWire.DecodeRequest(
                frame,
                expectedGeneration: 9,
                expectedRequestId: 17,
                new HttpServerOptions { Host = "127.0.0.1" }
            )
        );
        Assert.Equal(
            $"Native HTTP request frame: unsupported version {unsupported}; expected {HttpNativeWire.Version}.",
            error.Message
        );
    }

    [Fact]
    public void ResponseHeaderFrame_HasLockedLittleEndianLayout()
    {
        byte[] frame = HttpNativeWire.EncodeResponseHeaders([
            new KeyValuePair<string, string>("x-test", "one"),
            new KeyValuePair<string, string>("x-test", "two"),
        ]);

        Assert.Equal("41485253", Convert.ToHexString(frame.AsSpan(0, 4)));
        Assert.Equal(
            "0000020000000600000003000000782D746573746F6E65" + "0600000003000000782D7465737474776F",
            Convert.ToHexString(frame.AsSpan(6))
        );
    }

    [Fact]
    public void CompletionByteEstimate_MatchesTheOwnedSnapshot()
    {
        IReadOnlyDictionary<string, IReadOnlyList<string>> headers = new Dictionary<string, IReadOnlyList<string>>
        {
            ["x-test"] = new[] { "one", "two" },
            ["content-type"] = new[] { "application/json" },
        };
        var response = new HttpBackendResponse(200, "payload"u8.ToArray(), headers);
        NativeHttpCompletion completion = NativeHttpCompletion.Create(1, 2, response);

        Assert.Equal(NativeHttpCompletion.EstimateBytes(response), completion.EstimatedBytes);
    }

    [Fact]
    public async Task CompletionBudget_RemainsHardWhenNormalAndErrorQueuesSaturate()
    {
        NativeHttpCompletion error = NativeHttpCompletion.Error(1, 1, 503);
        await using var backend = new NativeHttpServerBackend();
        backend.ConfigureCompletionBudgetForTests(error.EstimatedBytes);

        backend.QueueCompletionForTests(
            1,
            new HttpBackendResponse(
                200,
                new byte[error.EstimatedBytes + 1],
                new Dictionary<string, IReadOnlyList<string>>()
            )
        );
        bool queuedSecondError = backend.QueueErrorCompletionForTests(2, 503);

        Assert.False(queuedSecondError);
        Assert.Equal(1, backend.CompletionCountForTests);
        Assert.Equal(error.EstimatedBytes, backend.CompletionBytesForTests);
    }

    [Fact]
    public async Task NativeBackend_AdministrativeAbandonDiscardsManagedCompletionsWithoutFfi()
    {
        NativeHttpCompletion error = NativeHttpCompletion.Error(1, 1, 503);
        await using var backend = new NativeHttpServerBackend();
        backend.ConfigureCompletionBudgetForTests(error.EstimatedBytes);
        Assert.True(backend.QueueErrorCompletionForTests(1, 503));

        Assert.True(backend.AbandonAfterNativeStop());

        Assert.Equal(0, backend.CompletionCountForTests);
        Assert.Equal(0, backend.CompletionBytesForTests);
    }

    [Fact]
    public void HttpNativeImportsAndCallback_ExplicitlyUseCdecl()
    {
        MethodInfo[] imports = typeof(NativeMethods)
            .GetMethods(BindingFlags.Static | BindingFlags.NonPublic)
            .Where(method =>
                method.Name.StartsWith("acacia_http_", StringComparison.Ordinal)
                && method.GetCustomAttribute<LibraryImportAttribute>() is not null
            )
            .ToArray();

        Assert.NotEmpty(imports);
        foreach (MethodInfo import in imports)
        {
            UnmanagedCallConvAttribute? convention = import.GetCustomAttribute<UnmanagedCallConvAttribute>();
            Assert.NotNull(convention);
            Assert.Contains(typeof(CallConvCdecl), convention.CallConvs!);
        }

        MethodInfo callback = typeof(NativeHttpServerBackend).GetMethod(
            "PumpFromNative",
            BindingFlags.Static | BindingFlags.NonPublic
        ) ?? throw new InvalidOperationException("Native HTTP pump callback was not found.");
        UnmanagedCallersOnlyAttribute? callbackConvention =
            callback.GetCustomAttribute<UnmanagedCallersOnlyAttribute>();
        Assert.NotNull(callbackConvention);
        Assert.Contains(typeof(CallConvCdecl), callbackConvention.CallConvs!);
    }

    [Fact]
    public void NativeRequestCancellation_IsKeyedBoundedAndContainsCallbacks()
    {
        var cancellations = new NativeHttpRequestCancellations();
        using var lifetime = new CancellationTokenSource();
        using NativeHttpRequestCancellations.Lease lease = cancellations.Register(7, 11, lifetime.Token);
        using CancellationTokenRegistration callback = lease.Token.Register(static () =>
            throw new InvalidOperationException("user cancellation failed")
        );

        Assert.Equal(1, cancellations.Count);
        Assert.False(cancellations.Cancel(7, 12));
        Assert.True(cancellations.Cancel(7, 11));
        Assert.True(lease.Token.IsCancellationRequested);
        Assert.False(lease.TryBeginCompletion());

        lease.Dispose();
        Assert.Equal(0, cancellations.Count);
    }

    [Fact]
    public async Task NativeRequestCancellation_NeverRunsUserCallbacksInline()
    {
        var cancellations = new NativeHttpRequestCancellations();
        using var lifetime = new CancellationTokenSource();
        using NativeHttpRequestCancellations.Lease lease = cancellations.Register(3, 5, lifetime.Token);
        var callbackEntered = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var releaseCallback = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        using CancellationTokenRegistration callback = lease.Token.Register(() =>
        {
            callbackEntered.TrySetResult();
            releaseCallback.Task.GetAwaiter().GetResult();
        });

        Task<bool> cancel = Task.Run(() => cancellations.Cancel(3, 5));
        try
        {
            await callbackEntered.Task.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
            Assert.True(await cancel.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken));
            Assert.False(lease.TryBeginCompletion());
        }
        finally
        {
            releaseCallback.TrySetResult();
            await cancel.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        }
    }

    [Fact]
    public void NativeRequestCancellation_AdministrativeAbandonDoesNotCancelUserTokens()
    {
        var cancellations = new NativeHttpRequestCancellations();
        using var lifetime = new CancellationTokenSource();
        using NativeHttpRequestCancellations.Lease lease = cancellations.Register(13, 21, lifetime.Token);
        int callbackCount = 0;
        using CancellationTokenRegistration callback = lease.Token.Register(() =>
            Interlocked.Increment(ref callbackCount)
        );

        Assert.True(cancellations.AbandonAll());

        Assert.Equal(0, cancellations.Count);
        Assert.Equal(0, Volatile.Read(ref callbackCount));
        Assert.False(lease.TryBeginCompletion());
        lifetime.Cancel();
        Assert.Equal(0, Volatile.Read(ref callbackCount));
    }

    [Fact]
    public async Task NativePumpGate_SerializesPumpAndStopWork()
    {
        var gate = new NativeHttpPumpGate();
        using var pumpEntered = new ManualResetEventSlim();
        using var releasePump = new ManualResetEventSlim();
        using var stopWaiting = new ManualResetEventSlim();

        Task pump = Task.Run(
            () =>
            {
                Assert.True(gate.TryEnter());
                try
                {
                    pumpEntered.Set();
                    releasePump.Wait(TimeSpan.FromSeconds(2));
                }
                finally
                {
                    gate.Exit();
                }
            },
            TestContext.Current.CancellationToken
        );
        Assert.True(pumpEntered.Wait(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken));
        Assert.False(gate.TryEnter());

        Task stop = Task.Run(
            () =>
            {
                stopWaiting.Set();
                Assert.True(gate.Enter(TimeSpan.FromSeconds(2), CancellationToken.None));
                gate.Exit();
            },
            TestContext.Current.CancellationToken
        );
        Assert.True(stopWaiting.Wait(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken));
        Assert.False(stop.IsCompleted);

        releasePump.Set();
        await Task.WhenAll(pump, stop).WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
    }

    [Fact]
    public void NativeStructs_HaveLockedAbiSizesAndConfigMapping()
    {
        Assert.Equal(96, Marshal.SizeOf<FfiHttpLimits>());
        Assert.Equal(104, Marshal.SizeOf<FfiHttpServerConfig>());
        Assert.Equal(8, Marshal.SizeOf<FfiHttpStartInfo>());
        Assert.Equal(24, Marshal.SizeOf<FfiHttpRequestProbe>());
        Assert.Equal(16, Marshal.SizeOf<FfiHttpRequestAborted>());
        Assert.Equal(144, Marshal.SizeOf<FfiHttpStats>());

        var options = new HttpServerOptions
        {
            Host = "127.0.0.1",
            MaxRequestTargetBytes = 101,
            MaxRequestHeaders = 102,
            MaxRequestHeaderBytes = 103,
            MaxRequestBodyBytes = 104,
            MaxResponseHeaders = 105,
            MaxResponseHeaderBytes = 106,
            MaxResponseBodyBytes = 107,
            MaxPendingRequests = 108,
            MaxPendingBytes = 109,
            MaxConnections = 110,
            MaxConcurrentRequests = 111,
            RequestTimeout = TimeSpan.FromMilliseconds(112),
            ShutdownTimeout = TimeSpan.FromMilliseconds(113),
        };

        FfiHttpServerConfig config = FfiHttpServerConfig.From(options);
        Assert.Equal(101UL, config.Limits.MaxRequestTargetBytes);
        Assert.Equal(102UL, config.Limits.MaxRequestHeaders);
        Assert.Equal(103UL, config.Limits.MaxRequestHeaderBytes);
        Assert.Equal(104UL, config.Limits.MaxRequestBodyBytes);
        Assert.Equal(105UL, config.Limits.MaxResponseHeaders);
        Assert.Equal(106UL, config.Limits.MaxResponseHeaderBytes);
        Assert.Equal(107UL, config.Limits.MaxResponseBodyBytes);
        Assert.Equal(108UL, config.Limits.MaxPendingRequests);
        Assert.Equal(109UL, config.Limits.MaxPendingBytes);
        Assert.Equal(110UL, config.Limits.MaxConnections);
        Assert.Equal(111UL, config.Limits.MaxConcurrentRequests);
        Assert.Equal(112UL, config.Limits.RequestTimeoutMilliseconds);
        Assert.Equal(113UL, config.ShutdownGraceMilliseconds);
    }

    [Fact]
    public void FromLaunch_RequiresTheKey()
    {
        WithLaunchValues(() =>
        {
            LaunchValues.Publish("net.listen", "192.0.2.7:1");

            var error = Assert.Throws<HttpServerException>(() => HttpServerOptions.FromLaunch());

            Assert.Equal(HttpServerError.InvalidConfig, error.Error);
            Assert.Contains("http.listen", error.Message, StringComparison.Ordinal);
        });
    }

    [Theory]
    [InlineData("0.0.0.0:0", "0.0.0.0", 0)]
    [InlineData("192.0.2.7:65535", "192.0.2.7", 65535)]
    [InlineData("[0:0:0:0:0:0:0:1]:9000", "::1", 9000)]
    public void FromLaunch_ReadsTheAddressAndKeepsTheOtherDefaults(string listen, string host, int port)
    {
        WithLaunchValues(() =>
        {
            LaunchValues.Publish("http.listen", listen);

            Assert.Equal(new HttpServerOptions { Host = host, Port = (ushort)port }, HttpServerOptions.FromLaunch());
        });
    }

    [Theory]
    [InlineData("")]
    [InlineData("127.0.0.1")]
    [InlineData("::1")]
    [InlineData("s3cr3t-t0k3n")]
    public void FromLaunch_RefusesAnyOtherTextWithoutRepeatingIt(string listen)
    {
        WithLaunchValues(() =>
        {
            LaunchValues.Publish("http.listen", listen);

            var error = Assert.Throws<HttpServerException>(() => HttpServerOptions.FromLaunch());

            Assert.Equal(HttpServerError.InvalidConfig, error.Error);
            Assert.Equal(
                $"acacia_http_server_launch_address failed with native status {(uint)StatusCode.InvalidArgument}: "
                    + "invalid HTTP server configuration: launch key `http.listen` needs one `<ip>:<port>` "
                    + "address, such as `127.0.0.1:0` or `[::1]:8080`",
                error.Message
            );
        });
    }

    private static void WithLaunchValues(Action test)
    {
        if (
            !NativeFfiFixture.IsAvailable(
                "http-launch-address",
                "acacia_http_server_launch_address",
                "acacia_launch_values_publish",
                "acacia_launch_values_test_world_install",
                "acacia_test_world_uninstall",
                "acacia_error_get_last",
                "acacia_error_clear"
            )
        )
            return;

        ulong world = NativeMethods.acacia_launch_values_test_world_install(1);
        Assert.NotEqual(0ul, world);
        try
        {
            test();
        }
        finally
        {
            Assert.NotEqual((byte)0, NativeTestFixtures.acacia_test_world_uninstall(world));
        }
    }

    private static byte[] CreateRequestFrame()
    {
        using var stream = new MemoryStream();
        using var writer = new BinaryWriter(stream, Encoding.UTF8, leaveOpen: true);
        writer.Write("AHRQ"u8);
        writer.Write(HttpNativeWire.Version);
        writer.Write((byte)0);
        writer.Write((byte)0);
        writer.Write((ulong)9);
        writer.Write((ulong)17);
        writer.Write((ulong)3);
        writer.Write((ulong)2750);

        byte[] method = "POST"u8.ToArray();
        byte[] target = "/players/player-7?tag=one"u8.ToArray();
        byte[] remote = "127.0.0.1:43100"u8.ToArray();
        byte[] body = "payload"u8.ToArray();
        writer.Write((uint)method.Length);
        writer.Write((uint)target.Length);
        writer.Write((uint)remote.Length);
        writer.Write((uint)2);
        writer.Write((uint)1);
        writer.Write((uint)body.Length);
        writer.Write(method);
        writer.Write(target);
        writer.Write(remote);
        WritePair(writer, "x-test"u8, "one"u8);
        WritePair(writer, "x-test"u8, "two"u8);
        WritePair(writer, "playerId"u8, "player-7"u8);
        writer.Write(body);
        writer.Flush();
        return stream.ToArray();
    }

    private static void WritePair(BinaryWriter writer, ReadOnlySpan<byte> name, ReadOnlySpan<byte> value)
    {
        writer.Write((uint)name.Length);
        writer.Write((uint)value.Length);
        writer.Write(name);
        writer.Write(value);
    }
}
