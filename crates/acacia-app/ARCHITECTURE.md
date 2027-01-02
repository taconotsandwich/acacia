# acacia-app

The application shell over the ECS: `App` with its world and schedule,
plugins and plugin groups, the clock table, frame demand, the settings
pipeline, launch values, exit and shutdown, application signals, native
plugin loading, and the optional console and profiler plugins.

Package: `acacia-core`. Zone: runtime.

## Responsibilities

- Owns `App`, the builder that adds plugins, systems, resources, events,
  settings providers and shutdown hooks, and runs frames on its `Schedule`.
- Owns `Plugin`, `PluginGroup` and the groups `MinimalPlugins`,
  `DefaultPlugins` and `ServerPlugins`.
- Owns `Time` and its clocks (`ClockId`, `ClockState`, `ClockError`) and
  `ControlledClock` for a host that fixes the frame delta.
- Owns `FrameDemand` and `FrameWork`, the update and render demand a
  host loop reads to decide whether to run a frame.
- Owns the settings pipeline: `SettingsProvider`, `SettingsRegistry`,
  `ProjectSettingsTables`, `SettingsScope`, the scan and load functions and,
  with `authoring`, the schema types the editor's settings UI reads.
- Owns the engine's own settings (`PlayerSettings`, `TagSettings`,
  `RenderLayerSettings`, `CollisionSettings`, `ZoneLayerSettings` and, with
  `authoring`, `TestingSettings`), `RenderLayerMask`, whose name lookups
  read `RenderLayerSettings`, and the `SortLayer` and `SortOrder` every
  renderer that sorts draws by.
- Owns `LaunchValues`, the text settings a process is started with and the
  values it publishes, and the only writer and reader of the line a
  published value travels on.
- Owns `AppExit`, the shutdown hooks, `ApplicationFocus`, `ApplicationLifecycle`
  and the `ApplicationSignalCursor` that turns them and exit into edges.
- Holds no domain logic: render, input, audio and the rest are plugins.

## Layout

| Module | Responsibility |
|---|---|
| `app` | `App`; `src/app/builder.rs`, `src/app/runtime.rs` (frames, `TickPanic`), `src/app/exit.rs`, `src/app/shutdown.rs`, `src/app/signals.rs`, `src/app/native_plugins.rs` |
| `plugin` | `Plugin`, `PluginGroup` |
| `time` | `Time`, `TimeState`, `ClockId`, `ClockState`, `ClockError` |
| `controlled_clock` | `ControlledClock`, `ControlledClockError` |
| `frame_demand` | `FrameDemand`, `FrameWork` |
| `launch_values` | `LaunchValues`, `LaunchValueError`; the host's `LaunchValuesState`, `LaunchKey`, `PublishedValue`, `parse_assignment` |
| `settings` | Provider trait, registry, schema; file scan, `SettingsDecodeError` and, with `authoring`, `is_authoring_only_settings`, the files of a runtime scope no game world has a provider for, in `src/settings/files.rs`, apply and script-claimed deferral (`UnownedProjectSettings`, `PendingProjectSettings`, `finalize_project_settings`) in `src/settings/load.rs` (with `authoring`, `load_authored_runtime_settings` loads a project's authored settings into a game's world without those files and the ones its caller says the game does not read), declaration order and `SettingsTableOrderError` in `src/settings/order.rs` |
| `player_settings` | `PlayerSettings`, `FrameUpdateMode`, `FrameRenderMode`, `PresentMode` (saved as `present_mode`), window and colour options, and the UI's default text scale and reduced motion with whether each follows the reader's system setting |
| `layer_settings`, `render_layer_mask`, `sort_layer`, `tag_settings`, `testing_settings` | Layer, collision and tag settings; `RenderLayerMask`; `SortLayer` and `SortOrder`; with `authoring`, where test runs keep their results, as paths relative to the project that decoding refuses when they are absolute or hold `..`, a drive or a share (`acacia_paths::project_relative`); only authoring tools read it: no plugin group registers it and no build stages it |
| `console_plugin` (`console`) | `ConsolePlugin`, `collect_logs_since` |
| `profiler_plugin` (`profiler`) | `ProfilerPlugin`, `ProfilerConfigRes`, `ProfilerStateRes` |
| `engine`, `script` | `engine`: cross-crate timing, settings and launch value plumbing (`TimeState`, whose `into_time` makes the `Time` of a world, `frame_*_mode_from_u8`, the host's part of `launch_values`); `script`: opt-in script API re-exports |

## Key types

- `App`: public `world` and `schedule`. `update` runs one full frame;
  `run_frame` runs the update or render half; `end_unrendered_frame`
  closes a frame whose render half is skipped; the guarded variants turn
  a system panic into `TickPanic`. `build_schedule` builds a schedule
  for an existing world.
- `Time`: a clock table whose first two entries are the built-in game and real
  clocks; custom clocks step with the same raw delta at their own scale.
  `TimeState::fixed_step_secs` is what one fixed step is on a given clock.
- `FrameDemand`: shared state; `take_work` consumes pending requests and a due timed update,
  which it names, and continuous modes always yield work. `take_window_renders` consumes the windows asked for one by one,
  named by number. `waker` asks for an update; `set_waker` is how a sleeping host loop hears.
- `SettingsProvider`: a resource with a `KEY`, a `SCOPE`, the `TYPE_NAME`
  of the C# class that reads the same file, and a decoder from a value
  table; `prepare_apply` validates before anything is written.
- `LaunchValues`: a resource a game reads with `get` and adds to with
  `publish`. The host adds it to the world, no plugin group does, and
  uses `LaunchValuesState` to set values by `LaunchKey`
  (`set_all_if_unset` for those of `[launch]`) and to `take_published` as
  `PublishedValue`s, the line `Display` prints and `parse_line` reads.

## Flow

`App::new` creates the world with `FrameDemand`, the engine event queue and the application events. The host
adds plugin groups and plugins, each of which registers systems and resources. Settings load with
`load_all_settings` from the project's settings directories. Each frame, `run_frame` begins the event queue
frame and runs the schedule; the time system in `EarlyUpdate` advances `Time` unless the host already advanced
it; then the application signals are published as events. On exit the host calls `shutdown`.

## Invariants and decisions

1. The real clock is always unpaused at scale 1 and cannot be removed;
   only custom clocks can be removed. Scales must be finite and non-negative.
2. A host that calls `advance_before_schedule` sets the frame delta
   itself, and the schedule's time update then leaves it alone; without
   `std` time advances only that way.
3. Settings load all or nothing: every table is first matched to a provider
   of its scope and prepared. A file's `type`, if it has one, must be the
   provider's `TYPE_NAME`. A duplicate key panics at registration.
4. The first `AppExit` request sets the exit code; later requests leave
   it. The signal cursor reports quit once and last, focus loss before
   suspension, and resume before focus gain.
5. Shutdown hooks run once in reverse registration order, each under
   `catch_unwind`; failures are collected, and the result is cached for
   later calls.
6. `ConsolePlugin` drains at most a batch per frame and replaces any
   overflow with one warning entry.
7. Native plugins load in-process and are trusted like project scripts;
   the scripting host is told through `PluginLibraryNotifier`, a pair of
   C function pointers, because this crate does not depend on it.
8. A `LaunchKey` segment holds no underscore, so a key and its `ACACIA_`
   environment name map to each other exactly.
9. A launch value can be a secret: no `LaunchValueError` message and no
   `Debug` output holds one. `read_env` takes the variables from its
   caller and never reads the process environment; a variable that is
   not UTF-8 stays unset, with a warning that names it.
10. `SortLayer` and `SortOrder` live here, not beside `SortLayerSettings` in
    `acacia-render`, so data lanes of dedicated servers reach them without it.

## Dependencies

- Workspace: `acacia-binary`, `acacia-core`, `acacia-ecs`,
  `acacia-events` (with `ecs`); `acacia-paths` with `std`;
  `acacia-console`, `acacia-profiler` and `acacia-dylib` by feature.
  External: `serde`, `thiserror`, `tracing`; `toml` with `authoring`;
  `web-time` and `web-sys` on `wasm32`.
- `dependency_contract` (`runtime_facing_crates_exclude_the_editor`)
  keeps `acacia-editor`, `acacia-editor-host` and `acacia-editor-app` out
  of this crate's dependency closure.
- Dependents: over a hundred crates, most runtime plugins, the editor
  and the tools.

## Features

- `std` (default): file settings, wall-clock time, guarded frames,
  `LaunchValuesState::read_env`.
- `authoring`: authored settings files, schema types and `TestingSettings`, with `toml`.
- `console`: `ConsolePlugin`. `profiler`, `profiler-gpu`:
  `ProfilerPlugin` and the matching `acacia-profiler` and `acacia-ecs`
  features.
- `dimension-2d`, `dimension-3d`: forwarded to `acacia-ecs`.
- `native-plugin-dylib`, `native-plugin-embedded`, `hot-reload`: native
  plugin loading through `acacia-dylib`, off `wasm32`.

## Testing

- `src/tests/`: `app` (frames, exit, shutdown, signals, native plugins), `time`, `controlled_clock.rs`,
  `frame_demand`, `settings`, `launch_values`, `player_settings`, `layer_settings`, `render_layer_mask.rs`,
  `sort_layer.rs`, `tag_settings.rs`, `testing_settings.rs`, `plugin_group_tests`, `console_plugin`,
  `profiler_plugin`.
- `breadth.acacia-app` runs the default features.

## Entry points

- `App::new`, `App::add_plugins`, `App::update`, `App::shutdown`.
- `DefaultPlugins`, `MinimalPlugins`, `ServerPlugins`.
- `load_all_settings` and `FrameDemand::take_work`.
- `script`: opt-in script surface re-exporting application time, signal, window and settings types, `RenderLayerMask`, `SortLayer`, `SortOrder`, the launch values, and `AppExit`.
