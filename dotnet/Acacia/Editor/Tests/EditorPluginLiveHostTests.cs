using System.Reflection;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.Json;
using Acacia.Editor.Authoring;
using Acacia.Editor.Diagnostics;
using Acacia.Editor.Routes;
using Acacia.Editor.Windows;
using Acacia.Engine;
using Xunit;

namespace Acacia.Editor.Tests;

public sealed class EditorPluginLiveHostTests
{
    [ThreadStatic]
    private static byte[]? _response;

    [ThreadStatic]
    private static List<string>? _requests;

    [Fact]
    public unsafe void A_registered_command_uses_the_live_transport_once_and_unbinds_cleanly()
    {
        delegate* unmanaged<delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int>, void> bind =
            &EditorPluginBootstrap.BindStartupHost;
        delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> dispatch = &Dispatch;
        _requests = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        bind(dispatch);
        try
        {
            session.Invoke(() =>
            {
                EditorCommandRegistry.Register(new CommandDescriptor("test.live", "Live", "Tests", ""), _ =>
                    EditorConsole.Clear()
                );
            });
            RouteValue(session, RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE, new { commandId = "test.live" });
            Assert.Equal(new[] { RouteIds.EDITOR_SESSION_CONSOLE_CLEAR }, _requests);
            bind(null);
            session.Invoke(() => Assert.Throws<EditorBridgeUnavailableException>(EditorConsole.Clear));
            Assert.Single(_requests);
        }
        finally
        {
            bind(null);
            _requests = null;
            _response = null;
        }
    }

    private static int? _resumedOn;

    private static async void ClearAfterYield()
    {
        await Task.Yield();
        _resumedOn = Environment.CurrentManagedThreadId;
        EditorConsole.Clear();
    }

    [Fact]
    public unsafe void An_awaiting_command_resumes_on_the_session_thread_at_the_next_tick()
    {
        delegate* unmanaged<delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int>, void> bind =
            &EditorPluginBootstrap.BindStartupHost;
        delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> dispatch = &Dispatch;
        _requests = new List<string>();
        _resumedOn = null;
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        bind(dispatch);
        try
        {
            session.Invoke(() =>
            {
                EditorCommandRegistry.Register(new CommandDescriptor("test.awaiting", "Awaiting", "Tests", ""), _ =>
                    ClearAfterYield()
                );
            });
            RouteValue(session, RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE, new { commandId = "test.awaiting" });
            Assert.Null(_resumedOn);
            Assert.Empty(_requests);

            Assert.Equal(1, session.Tick().Ran);
            Assert.Equal(Environment.CurrentManagedThreadId, _resumedOn);
            Assert.Equal(new[] { RouteIds.EDITOR_SESSION_CONSOLE_CLEAR }, _requests);
            Assert.Equal(0, session.Tick().Ran);
        }
        finally
        {
            bind(null);
            _requests = null;
            _response = null;
        }
    }

    [Route("Tests.Editor.Session.Live.Clear", Scope = RouteScope.Session, Kind = RouteKind.Mutation, Agent = true)]
    internal static async Task ClearFromRoute()
    {
        await Task.Yield();
        EditorConsole.Clear();
    }

    [Fact]
    public unsafe void Script_route_calls_the_current_live_host_and_reports_unbinding()
    {
        delegate* unmanaged<delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int>, void> bind =
            &EditorPluginBootstrap.BindStartupHost;
        delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> dispatch = &Dispatch;
        _requests = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting([
            typeof(EditorPluginLiveHostTests).Assembly.Location,
        ]);
        bind(dispatch);
        try
        {
            JsonElement Run() =>
                RouteTests.Wait(
                    session,
                    "live",
                    RouteTests.Call(session, "routeStart", "live", "Tests.Editor.Session.Live.Clear")
                );
            var result = Run();
            Assert.True(result.TryGetProperty("value", out _));
            Assert.Equal(new[] { RouteIds.EDITOR_SESSION_CONSOLE_CLEAR }, _requests);
            bind(null);
            result = Run();
            Assert.Equal("tool_failed", result.GetProperty("error").GetProperty("code").GetString());
            Assert.Single(_requests);
        }
        finally
        {
            bind(null);
            _requests = null;
            _response = null;
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    private static unsafe int Dispatch(byte* input, int length, byte* output, int capacity)
    {
        if (input != null)
        {
            byte[] bytes = new ReadOnlySpan<byte>(input, length).ToArray();
            using var request = JsonDocument.Parse(bytes);
            _requests!.Add(request.RootElement.GetProperty("api").GetString()!);
            _response = Encoding.UTF8.GetBytes(
                """
                {"value":null,"error":null,"message":"","refreshHints":[]}
                """
            );
        }
        if (_response is null)
            return -1;
        if (capacity >= _response.Length)
            _response.CopyTo(new Span<byte>(output, capacity));
        return _response.Length;
    }

    [Fact]
    public void Reload_RestoresSerializedWindowFieldsBeforeOnEnable()
    {
        var paths = new[] { typeof(RestoredWindow).Assembly.Location };
        var first = EditorPluginBootstrap.CreateStartupSessionForTesting(paths);
        EditorPluginBootstrap.EditorPluginStartupSession? next = null;
        try
        {
            first.Invoke(() => first.Windows.OpenById(RestoredWindow.Id));
            var before = first.Windows.OpenWindow(RestoredWindow.Id)!;
            SetField(before, nameof(RestoredWindow.Count), 7);
            SetField(before, "label", "kept");
            SetField(before, nameof(RestoredWindow.Transient), 3);

            next = EditorPluginBootstrap.ReloadForTesting(first, paths);

            var after = next.Windows.OpenWindow(RestoredWindow.Id)!;
            Assert.NotSame(before.GetType(), after.GetType());
            Assert.Equal("7|kept|0", after.GetType().GetField(nameof(RestoredWindow.SeenOnEnable))!.GetValue(after));
        }
        finally
        {
            next?.Dispose();
            first.Dispose();
        }
    }

    private sealed class RoutedWindow : EditorWindow
    {
        public const string Id = "tests.routed";
    }

    private static JsonElement Route(
        EditorPluginBootstrap.EditorPluginStartupSession session,
        string api,
        object? arguments = null
    ) =>
        JsonSerializer.SerializeToElement(
            session.DispatchRoute(JsonSerializer.Serialize(new { api, arguments = arguments ?? new { } })),
            EditorPluginBootstrap.JsonOptions
        );

    private static JsonElement RouteValue(
        EditorPluginBootstrap.EditorPluginStartupSession session,
        string api,
        object? arguments = null
    )
    {
        var response = Route(session, api, arguments);
        Assert.True(response.GetProperty("error").ValueKind == JsonValueKind.Null, response.ToString());
        return response.GetProperty("value");
    }

    private static string RouteError(
        EditorPluginBootstrap.EditorPluginStartupSession session,
        string api,
        object? arguments = null
    )
    {
        var response = Route(session, api, arguments);
        Assert.True(response.GetProperty("error").ValueKind == JsonValueKind.Object, response.ToString());
        return response.GetProperty("error").GetProperty("kind").GetString()!;
    }

    [Fact]
    public void A_dispatched_route_names_open_windows_by_id_and_window_types_by_full_name()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        session.Invoke(() =>
            EditorWindowRegistry.Register(
                new EditorWindowDescriptor(RoutedWindow.Id, "Routed", "Tests", DockArea.Right),
                () => new RoutedWindow()
            )
        );
        var windowType = typeof(RoutedWindow).FullName;

        var registered = RouteValue(session, RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_GET_REGISTERED_WINDOWS)
            .EnumerateArray()
            .Single(window => window.GetProperty("id").GetString() == RoutedWindow.Id);
        Assert.Equal("Routed", registered.GetProperty("title").GetString());
        Assert.Equal("Right", registered.GetProperty("defaultDockArea").GetString());
        Assert.Equal(
            JsonValueKind.Null,
            RouteValue(session, RouteIds.EDITOR_WINDOW_WINDOWS_TRY_FIND, new { windowType }).ValueKind
        );

        Assert.Equal(
            RoutedWindow.Id,
            RouteValue(session, RouteIds.EDITOR_WINDOW_WINDOWS_OPEN, new { windowType }).GetString()
        );
        Assert.Equal(
            RoutedWindow.Id,
            RouteValue(session, RouteIds.EDITOR_WINDOW_WINDOWS_TRY_FIND, new { windowType }).GetString()
        );
        Assert.Equal(
            [RoutedWindow.Id],
            RouteValue(session, RouteIds.EDITOR_WINDOW_WINDOW_REGISTRY_GET_OPEN_WINDOWS)
                .EnumerateArray()
                .Select(id => id.GetString()!)
        );
        RouteValue(session, RouteIds.EDITOR_WINDOW_WINDOWS_REPAINT, new { window = RoutedWindow.Id });
        Assert.Equal(1UL, session.Windows.GetOpenWindowContents()[RoutedWindow.Id].Repaints);

        RouteValue(session, RouteIds.EDITOR_WINDOW_WINDOWS_CLOSE, new { window = RoutedWindow.Id });
        Assert.Null(session.Windows.OpenWindow(RoutedWindow.Id));
        Assert.Equal(
            "InvalidArguments",
            RouteError(session, RouteIds.EDITOR_WINDOW_WINDOWS_CLOSE, new { window = RoutedWindow.Id })
        );
        Assert.Equal(
            "InvalidArguments",
            RouteError(session, RouteIds.EDITOR_WINDOW_WINDOWS_OPEN, new { windowType = "Tests.Unregistered" })
        );
    }

    [Fact]
    public void A_dispatched_route_runs_commands_and_asset_actions_with_their_context()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        CommandContext? command = null;
        AssetActionContext? action = null;
        session.Invoke(() =>
        {
            EditorCommandRegistry.Register(new CommandDescriptor("tests.command", "Command", "Tests", ""), context =>
                command = context
            );
            EditorCommandRegistry.Register(new CommandDescriptor("tests.throws", "Throws", "Tests", ""), _ =>
                throw new ArgumentException("the handler refused")
            );
            AssetActionRegistry.Register(
                new AssetActionDescriptor("tests.action", "Tests/Action", "Action", [".txt"], "document", 0),
                context => action = context
            );
        });

        RouteValue(session, RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE, new { commandId = "tests.command" });
        Assert.Equal("tests.command", command!.CommandId);
        Assert.Empty(command.Arguments);
        RouteValue(
            session,
            RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE,
            new
            {
                commandId = (string?)null,
                context = new { commandId = "tests.command", arguments = new { mode = "fast" } },
            }
        );
        Assert.Equal("fast", command.Arguments["mode"]);

        const string asset = "0b1f1c1e-6a55-4a67-9f0e-0a2d5e6f7a8b";
        RouteValue(
            session,
            RouteIds.EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE,
            new
            {
                context = new
                {
                    actionId = "tests.action",
                    asset,
                    path = "assets/notes.txt",
                    arguments = new { mode = "slow" },
                },
            }
        );
        Assert.Equal("tests.action", action!.ActionId);
        Assert.Equal(AssetId.Parse(asset), action.Asset);
        Assert.Equal("assets/notes.txt", action.Path);
        Assert.Equal("slow", action.Arguments["mode"]);

        Assert.Equal(
            "HostFailure",
            RouteError(session, RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE, new { commandId = "tests.throws" })
        );
        Assert.Equal(
            "MissingRoute",
            RouteError(session, RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE, new { commandId = "tests.unknown" })
        );
        foreach (
            var arguments in new object[]
            {
                new { },
                new { context = new { arguments = new { mode = "fast" } } },
                new { context = new { commandId = "tests.command", arguments = new { mode = 1 } } },
                new { context = new { commandId = "tests.command", arguments = "fast" } },
            }
        )
            Assert.Equal("InvalidArguments", RouteError(session, RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE, arguments));
        Assert.Equal(
            "InvalidArguments",
            RouteError(
                session,
                RouteIds.EDITOR_WINDOW_ASSET_ACTION_REGISTRY_EXECUTE,
                new
                {
                    context = new
                    {
                        actionId = "tests.action",
                        asset = "notes",
                        path = "assets/notes.txt",
                    },
                }
            )
        );
    }

    [Fact]
    public void A_dispatched_route_the_native_editor_serves_is_refused_without_calling_it()
    {
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        Assert.Equal("MissingRoute", RouteError(session, RouteIds.EDITOR_SESSION_CONSOLE_CLEAR));
    }

    [Fact]
    public void Managed_route_registration_refuses_duplicates_and_unloads_only_its_own_handlers()
    {
        const string routeA = "Tests.Editor.Session.ManagedRoute.Alpha";
        const string routeB = "Tests.Editor.Session.ManagedRoute.Beta";
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        session.Invoke(() =>
        {
            var routes = EditorApi.NativeHost.Routes;
            routes.Register(routeA, "OwnerAlpha", args =>
                EditorHostResponse.Success(
                    new { count = args["count"].AsI64(), nested = args["nested"].AsObject()["flag"].AsBool() }
                )
            );
            routes.Register(routeB, "OwnerBeta", _ => EditorHostResponse.Success("beta-ok"));

            var duplicate = Assert.Throws<InvalidOperationException>(() =>
                routes.Register(routeA, "OwnerGamma", _ => EditorHostResponse.Success())
            );
            Assert.Contains("OwnerAlpha", duplicate.Message, StringComparison.Ordinal);
            Assert.Contains("OwnerGamma", duplicate.Message, StringComparison.Ordinal);
        });

        var alpha = RouteValue(session, routeA, new { count = 3, nested = new { flag = true } });
        Assert.Equal(3, alpha.GetProperty("count").GetInt32());
        Assert.True(alpha.GetProperty("nested").GetBoolean());
        Assert.Equal("beta-ok", RouteValue(session, routeB).GetString());

        session.Invoke(() =>
        {
            var routes = EditorApi.NativeHost.Routes;
            Assert.False(routes.Unregister(routeB, "OwnerAlpha"));
            routes.UnregisterOwner("OwnerAlpha");
        });

        Assert.Equal("beta-ok", RouteValue(session, routeB).GetString());
        var unloaded = Route(session, routeA, new { count = 3 });
        Assert.Equal("State", unloaded.GetProperty("error").GetProperty("kind").GetString());
        var message = unloaded.GetProperty("error").GetProperty("message").GetString()!;
        Assert.Contains("OwnerAlpha", message, StringComparison.Ordinal);
        Assert.DoesNotContain("unknown route", message, StringComparison.OrdinalIgnoreCase);

        session.Invoke(() =>
            EditorApi.NativeHost.Routes.Register(routeA, "OwnerDelta", _ => EditorHostResponse.Success("reloaded"))
        );
        Assert.Equal("reloaded", RouteValue(session, routeA).GetString());
    }

    [Fact]
    public void Bespoke_package_tool_bootstrap_exports_do_not_exist()
    {
        const BindingFlags Flags = BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.Static;
        Assert.Null(typeof(EditorPluginBootstrap).GetMethod("InvokeTerrain2DShapeTool", Flags));
        Assert.Null(typeof(EditorPluginBootstrap).GetMethod("InvokeTilemapBrush", Flags));
    }

    [ThreadStatic]
    private static EditorPluginBootstrap.EditorPluginStartupSession? _commandsSession;

    [Fact]
    public unsafe void Commands_routes_from_CSharp_use_the_live_host_transport_without_looping()
    {
        delegate* unmanaged<delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int>, void> bind =
            &EditorPluginBootstrap.BindStartupHost;
        delegate* unmanaged[Cdecl]<byte*, int, byte*, int, int> dispatch = &DispatchCommandsHost;
        _requests = new List<string>();
        using var session = EditorPluginBootstrap.CreateStartupSessionForTesting(Array.Empty<string>());
        _commandsSession = session;
        bind(dispatch);
        try
        {
            string? nestedMode = null;
            session.Invoke(() =>
            {
                EditorCommandRegistry.Register(new CommandDescriptor("cs.nested", "Nested", "Tests", ""), ctx =>
                    nestedMode = ctx.Arguments.TryGetValue("mode", out var value) ? value : null
                );
                EditorCommandRegistry.Register(new CommandDescriptor("cs.throws", "Throws", "Tests", ""), _ =>
                    throw new InvalidOperationException("boom from cs")
                );

                var commands = EditorCommandRegistry.GetAll();
                Assert.Contains(commands, c => c.Id == "menu:Fixture/Rust Command");
                var searched = EditorCommandRegistry.Search("rust");
                Assert.Equal("menu:Fixture/Rust Command", Assert.Single(searched).Id);
                var menus = EditorCommandRegistry.GetAllMenuItems();
                Assert.Contains(menus, m => m.Path == "Fixture/Rust Command" && m.Order == 5);
                var shortcuts = EditorCommandRegistry.GetAllShortcuts();
                Assert.Contains(shortcuts, s => s.CommandId == "fixture.rust.shortcut" && s.Shortcut == "Ctrl+Alt+N");

                EditorCommandRegistry.Execute("menu:Fixture/Rust Command");
                EditorCommandRegistry.Execute(
                    new CommandContext("cs.nested", new Dictionary<string, string> { ["mode"] = "nested-ok" })
                );
                Assert.Equal("nested-ok", nestedMode);

                int beforeUnknown = _requests.Count;
                Assert.Throws<EditorBridgeUnavailableException>(() => EditorCommandRegistry.Execute("missing.unknown"));
                Assert.Equal(beforeUnknown + 1, _requests.Count);

                var failure = Assert.Throws<EditorHostException>(() => EditorCommandRegistry.Execute("cs.throws"));
                Assert.Equal(EditorHostErrorKind.HostFailure, failure.Kind);
                Assert.Contains("boom from cs", failure.Message);
            });
        }
        finally
        {
            bind(null);
            _commandsSession = null;
            _requests = null;
            _response = null;
        }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(System.Runtime.CompilerServices.CallConvCdecl) })]
    private static unsafe int DispatchCommandsHost(byte* input, int length, byte* output, int capacity)
    {
        if (input != null)
        {
            byte[] bytes = new ReadOnlySpan<byte>(input, length).ToArray();
            string json = Encoding.UTF8.GetString(bytes);
            using var request = JsonDocument.Parse(bytes);
            string api = request.RootElement.GetProperty("api").GetString()!;
            _requests!.Add(api);
            object? payload = api switch
            {
                RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_COMMANDS or RouteIds.EDITOR_WINDOW_COMMANDS_SEARCH => new
                {
                    value = new[]
                    {
                        new
                        {
                            id = "menu:Fixture/Rust Command",
                            displayName = "Rust Command",
                            category = "Fixture",
                            description = "",
                        },
                    },
                    error = (object?)null,
                    message = "",
                    refreshHints = Array.Empty<string>(),
                },
                RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_MENU_ITEMS => new
                {
                    value = new[]
                    {
                        new
                        {
                            path = "Fixture/Rust Command",
                            commandId = "menu:Fixture/Rust Command",
                            order = 5,
                        },
                    },
                    error = (object?)null,
                    message = "",
                    refreshHints = Array.Empty<string>(),
                },
                RouteIds.EDITOR_WINDOW_COMMANDS_GET_REGISTERED_SHORTCUTS => new
                {
                    value = new[]
                    {
                        new
                        {
                            commandId = "fixture.rust.shortcut",
                            shortcut = "Ctrl+Alt+N",
                            context = (string?)null,
                        },
                    },
                    error = (object?)null,
                    message = "",
                    refreshHints = Array.Empty<string>(),
                },
                RouteIds.EDITOR_WINDOW_COMMANDS_EXECUTE => HandleHostExecute(request.RootElement, json),
                _ => new
                {
                    value = (object?)null,
                    error = (object?)new { kind = "MissingRoute", message = "unhandled" },
                    message = "",
                    refreshHints = Array.Empty<string>(),
                },
            };
            _response = Encoding.UTF8.GetBytes(JsonSerializer.Serialize(payload, EditorPluginBootstrap.JsonOptions));
        }
        if (_response is null)
            return -1;
        if (capacity >= _response.Length)
            _response.CopyTo(new Span<byte>(output, capacity));
        return _response.Length;
    }

    private static object HandleHostExecute(JsonElement root, string requestJson)
    {
        var args = root.GetProperty("arguments");
        string id =
            args.TryGetProperty("context", out var ctx) && ctx.ValueKind == JsonValueKind.Object
                ? ctx.GetProperty("commandId").GetString()!
                : args.GetProperty("commandId").GetString()!;
        if (id == "menu:Fixture/Rust Command")
            return new
            {
                value = (object?)null,
                error = (object?)null,
                message = "",
                refreshHints = Array.Empty<string>(),
            };
        if (id is "cs.nested" or "cs.throws")
            return _commandsSession!.DispatchRoute(requestJson);
        return new
        {
            value = (object?)null,
            error = (object?)
                new { kind = "MissingRoute", message = $"No editor command is registered with id '{id}'." },
            message = "",
            refreshHints = Array.Empty<string>(),
        };
    }

    private static void SetField(object target, string name, object value) =>
        target
            .GetType()
            .GetField(name, BindingFlags.Instance | BindingFlags.Public | BindingFlags.NonPublic)!
            .SetValue(target, value);
}
