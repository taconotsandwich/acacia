import json
import os
from pathlib import Path
import shutil
import socket
import subprocess
import tarfile
import time

root = Path(__file__).resolve().parent
payload = root / "unpacked"
with tarfile.open(root / "bundle.tar.gz") as archive:
    archive.extractall(payload, filter="data")
bundle = payload / "bundle"
project = Path.cwd() / "target/ui-project"
shutil.copytree(bundle / "resources/samples/sample-3d-minimal", project, dirs_exist_ok=True)
endpoint = Path(os.environ["XDG_RUNTIME_DIR"]) / "acacia-ui.sock"
log_path = Path.cwd() / "target/ui-editor.log"
with log_path.open("wb") as log:
    app = subprocess.Popen([str(bundle / "bin/acacia-editor-app"), str(project), f"--serve={endpoint}"], stdout=log, stderr=log)
    try:
        deadline = time.monotonic() + 90
        while not endpoint.exists():
            if app.poll() is not None:
                raise RuntimeError(f"packaged editor exited {app.returncode}: {log_path.read_text(errors='replace')}")
            if time.monotonic() >= deadline:
                raise TimeoutError(f"packaged editor did not open its control endpoint: {log_path.read_text(errors='replace')}")
            time.sleep(0.1)
        with socket.socket(socket.AF_UNIX) as client:
            client.settimeout(30)
            client.connect(str(endpoint))
            reader = client.makefile("rb")
            client.sendall(
                json.dumps(
                    {
                        "api": "agentic.run",
                        "arguments": {"operation": "Acacia.Editor.Headless.Snapshot", "args": {}},
                    }
                ).encode()
                + b"\n"
            )
            reply = json.loads(reader.readline())
            if reply.get("error") is not None:
                raise RuntimeError(reply)
            job = reply["value"]
            job_id = job["jobId"]
            job_deadline = time.monotonic() + 30
            while job.get("status") in ("queued", "running"):
                if time.monotonic() >= job_deadline:
                    raise TimeoutError(job)
                time.sleep(0.01)
                client.sendall(
                    json.dumps({"api": "agentic.observe", "arguments": {"jobId": job_id}}).encode() + b"\n"
                )
                observed = json.loads(reader.readline())
                if observed.get("error") is not None:
                    raise RuntimeError(observed)
                job = observed["value"]["job"]
        if job.get("status") != "succeeded":
            raise RuntimeError(job)
        if Path(job["result"]["value"]["projectPath"]).resolve() != project.resolve():
            raise AssertionError(job)
        print("packaged editor launched and answered the live project snapshot")
    finally:
        if app.poll() is None:
            app.terminate()
            try:
                app.wait(timeout=10)
            except subprocess.TimeoutExpired:
                app.kill()
                app.wait()
