import contextlib
import importlib.machinery
import importlib.util
import io
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from tween_reference import reference_environment, validate_cargo_config, validate_reference

ROOT = Path(__file__).resolve().parents[2]
REFERENCE = json.loads((ROOT / "crates/acacia-tween/tests/performance-budgets.json").read_text())["reference"]
BUILD = REFERENCE["build"]
RUST = f"host: {BUILD['host']}\ncommit-hash: {BUILD['rust_commit']}"


class ReferenceTests(unittest.TestCase):
    def test_incompatible_overrides_are_rejected(self):
        overrides = {
            "CARGO_PROFILE_TEST_OPT_LEVEL": "3",
            "CARGO_PROFILE_DEV_OPT_LEVEL": "0",
            "CARGO_PROFILE_TEST_DEBUG": "2",
            "CARGO_PROFILE_TEST_LTO": "true",
            "CARGO_PROFILE_TEST_BUILD_OVERRIDE_OPT_LEVEL": "0",
            "CARGO_INCREMENTAL": "1",
            "CARGO_BUILD_TARGET": "aarch64-unknown-linux-gnu",
            "RUSTFLAGS": "-C opt-level=3",
            "CARGO_ENCODED_RUSTFLAGS": "-C\x1fopt-level=3",
            "CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_RUSTFLAGS": "-C target-cpu=native",
            "RUSTC_WRAPPER": "another-compiler",
            "Configuration": "Release",
            "Optimize": "true",
            "DOTNET_JitStress": "1",
            "COMPlus_TieredCompilation": "0",
        }
        for key, value in overrides.items():
            with self.subTest(key=key), self.assertRaisesRegex(ValueError, key):
                reference_environment({key: value}, BUILD)

    def test_supported_environment_is_pinned(self):
        caller = {"CARGO_BUILD_JOBS": "8", "DOTNET_CLI_HOME": "/tmp/test-dotnet"}
        expected = caller | BUILD["environment"]
        self.assertEqual(reference_environment(caller, BUILD), expected)
        self.assertEqual(reference_environment(expected, BUILD), expected)
        with self.assertRaisesRegex(ValueError, "CARGO_ENCODED_RUSTFLAGS"):
            reference_environment({"CARGO_ENCODED_RUSTFLAGS": ""}, BUILD)

    def test_cargo_config_cannot_override_profile_target_or_compiler(self):
        for config in [
            {"profile": {"test": {"opt-level": 3}}},
            {"build": {"target": "aarch64-unknown-linux-gnu"}},
            {"build": {"rustc-wrapper": "wrapper"}},
            {"target": {BUILD["host"]: {"linker": "different-linker"}}},
            {"target": {"cfg(unix)": {"runner": "emulator"}}},
            {"include": ["unvalidated.toml"]},
            {"env": {"CARGO_ENCODED_RUSTFLAGS": {"value": "", "force": True}}},
            {"env": {"CARGO_PROFILE_TEST_OPT_LEVEL": {"value": "3", "force": True}}},
        ]:
            with self.subTest(config=config), self.assertRaises(ValueError):
                validate_cargo_config(config, BUILD)
        validate_cargo_config({"target": {BUILD["host"]: {
            "rustflags": ["-C", "link-arg=-fuse-ld=mold"]}}}, BUILD)

    def test_manifest_compiler_and_sdk_are_part_of_identity(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "Cargo.toml").write_bytes((ROOT / "Cargo.toml").read_bytes())
            with patch("tween_reference.cargo_configs", return_value=[]), \
                    patch("tween_reference.platform.system", return_value="Linux"), \
                    patch("tween_reference.platform.machine", return_value="x86_64"):
                arguments = (root, {}, REFERENCE, RUST, BUILD["dotnet_sdk"], REFERENCE["cpu"])
                _, identity = validate_reference(*arguments)
                self.assertEqual(len(identity["identity"]), 64)
                for rust, sdk in [(RUST + "different", BUILD["dotnet_sdk"]), (RUST, "0.0.0")]:
                    with self.assertRaises(ValueError):
                        validate_reference(root, {}, REFERENCE, rust, sdk, REFERENCE["cpu"])
                (root / "Cargo.toml").write_text('[profile.dev]\nopt-level=3\n')
                with self.assertRaisesRegex(ValueError, "profiles"):
                    validate_reference(*arguments)

    def test_runner_rejects_override_before_starting_builds(self):
        loader = importlib.machinery.SourceFileLoader("tween_runner", str(ROOT / ".config/just/tween-runtime-check"))
        spec = importlib.util.spec_from_loader(loader.name, loader)
        runner = importlib.util.module_from_spec(spec)
        loader.exec_module(runner)

        def capture(*command):
            return {
                ("git", "rev-parse", "--git-common-dir"): str(ROOT / ".git"),
                ("git", "status", "--porcelain"): "",
                ("rustc", "-Vv"): RUST,
                ("dotnet", "--version"): BUILD["dotnet_sdk"],
                ("lscpu",): REFERENCE["cpu"],
            }[command]

        with tempfile.TemporaryDirectory() as directory:
            error = io.StringIO()
            with patch.object(runner, "capture", side_effect=capture), \
                    patch.object(runner.subprocess, "run") as run, \
                    patch.dict(os.environ, {"CARGO_PROFILE_TEST_OPT_LEVEL": "3"}, clear=True), \
                    patch("sys.argv", ["tween-runtime-check", directory, "--performance"]), \
                    contextlib.redirect_stderr(error), self.assertRaises(SystemExit) as exit:
                runner.main()
            self.assertEqual(exit.exception.code, 2)
            self.assertIn("CARGO_PROFILE_TEST_OPT_LEVEL", error.getvalue())
            self.assertFalse((Path(directory) / "execution.json").exists())
            run.assert_not_called()
