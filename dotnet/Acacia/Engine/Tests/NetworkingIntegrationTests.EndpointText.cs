using Acacia.Engine.Networking;
using Xunit;

namespace Acacia.Engine.Tests;

public sealed partial class NetworkingIntegrationTests
{
    [Theory]
    [InlineData("quic://play.example:7777", "play.example", 7777, "quic://play.example:7777")]
    [InlineData(" QUIC://play.example:7777/ ", "play.example", 7777, "quic://play.example:7777")]
    [InlineData("quic://[::1]:7777", "::1", 7777, "quic://[::1]:7777")]
    [InlineData("quic://127.0.0.1:0", "127.0.0.1", 0, "quic://127.0.0.1:0")]
    [InlineData("quic://b\u00FCcher.example:65535", "b\u00FCcher.example", 65535, "quic://b\u00FCcher.example:65535")]
    public void EndpointText_ReadsAndWritesQuic(string text, string host, int port, string written)
    {
        NetworkEndpoint endpoint = NetworkEndpoint.Parse(text);

        Assert.Equal(NetworkEndpoint.Quic(host, (ushort)port), endpoint);
        Assert.Equal(host, endpoint.Host);
        Assert.Equal(port, endpoint.Port);
        Assert.Equal(written, endpoint.ToString());
        Assert.Equal(endpoint, NetworkEndpoint.Parse(written));
    }

    [Theory]
    [InlineData("ws://10.0.0.1:0", "10.0.0.1", 0, "/", false, "ws://10.0.0.1:0/")]
    [InlineData("ws://[2001:db8::7]:80/a", "2001:db8::7", 80, "/a", false, "ws://[2001:db8::7]:80/a")]
    [InlineData("wss://[::1]:443", "::1", 443, "/", true, "wss://[::1]:443/")]
    [InlineData("WSS://game_1.play-er.example:443/match/1", "game_1.play-er.example", 443, "/match/1", true, null)]
    public void EndpointText_ReadsAndWritesWebSocket(
        string text,
        string host,
        int port,
        string path,
        bool secure,
        string? written
    )
    {
        NetworkEndpoint endpoint = NetworkEndpoint.Parse(text);
        written ??= "wss://game_1.play-er.example:443/match/1";

        Assert.Equal(NetworkEndpoint.WebSocket(host, (ushort)port, path, secure), endpoint);
        Assert.Equal(written, endpoint.ToString());
        Assert.Equal(endpoint, NetworkEndpoint.Parse(written));
    }

    [Fact]
    public void EndpointText_WritesWhatCodeMade()
    {
        Assert.Equal("quic://[::1]:7777", NetworkEndpoint.Quic("[::1]", 7777).ToString());
        Assert.Equal("quic://[::1]:7777", NetworkEndpoint.Quic("[::1]:7777").ToString());
        Assert.Equal("quic://play.example:0", NetworkEndpoint.Quic("play.example", 0).ToString());
        Assert.Equal("ws://localhost:80/", NetworkEndpoint.WebSocket("localhost", 80, "").ToString());
        Assert.Equal("ws://localhost:80/a", NetworkEndpoint.WebSocket("localhost", 80, "a").ToString());
        Assert.Equal(
            "wss://play.example:443/a/b",
            NetworkEndpoint.WebSocket(new Uri("wss://play.example/a/b")).ToString()
        );
        Assert.Equal(string.Empty, default(NetworkEndpoint).ToString());
    }

    [Theory]
    [InlineData("")]
    [InlineData("s3cret")]
    [InlineData("s3cret:1")]
    [InlineData("://s3cret:1")]
    [InlineData("http://s3cret:1")]
    [InlineData("quic:s3cret:1")]
    [InlineData("quic://s3cret")]
    [InlineData("quic://s3cret:")]
    [InlineData("quic://:1")]
    [InlineData("quic://s3cret:+1")]
    [InlineData("quic://s3cret:-1")]
    [InlineData("quic://s3cret: 1")]
    [InlineData("quic://s3cret:1\0")]
    [InlineData("quic://s3cret:65536")]
    [InlineData("quic:// s3cret:1")]
    [InlineData("quic://s3cret:1/path")]
    [InlineData("quic://s3cret:1?query")]
    [InlineData("quic://s3cret:1#fragment")]
    [InlineData("quic://user@s3cret:1")]
    [InlineData("quic://::1:1")]
    [InlineData("quic://[::1]")]
    [InlineData("quic://[::1:1")]
    [InlineData("quic://[::1%1]:1")]
    [InlineData("quic://[::1/64]:1")]
    [InlineData("quic://[[::1]]:1")]
    [InlineData("quic://[127.0.0.1]:1")]
    [InlineData("quic://[s3cret]:1")]
    [InlineData("ws://user:s3cret@host:1/")]
    [InlineData("ws://s3cret:1/?query")]
    [InlineData("ws://s3cret:1/#fragment")]
    [InlineData("ws://s3cret/path")]
    [InlineData("wss://s3cret:1/a\tb")]
    public void EndpointText_RefusesAnyOtherTextWithoutRepeatingIt(string text)
    {
        var error = Assert.Throws<FormatException>(() => NetworkEndpoint.Parse(text));

        Assert.Equal(
            "a network endpoint is `quic://<host>:<port>`, `ws://<host>:<port>[/path]` or "
                + "`wss://<host>:<port>[/path]`, with an IPv6 host in brackets and no user info, query or fragment",
            error.Message
        );
        Assert.Null(error.InnerException);
        Assert.DoesNotContain("s3cret", error.ToString());
    }

    [Fact]
    public void EndpointText_RefusesNull()
    {
        Assert.Equal("text", Assert.Throws<ArgumentNullException>(() => NetworkEndpoint.Parse(null!)).ParamName);
    }
}
