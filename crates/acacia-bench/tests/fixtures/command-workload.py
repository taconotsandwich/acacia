import json
import os
from pathlib import Path
import shutil
import sys
import time

if sys.argv[1] == "build":
    destination = Path(sys.argv[2])
    destination.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(__file__, destination / "workload.py")
    data=Path(__file__).parent / "value.txt"
    if data.exists():
        shutil.copyfile(data,destination / "value.txt")
else:
    started=time.perf_counter_ns()
    timed=sys.argv[1] in ("timed","timed-warmup-breach")
    if timed:
        time.sleep(0.002)
    data=Path.cwd() / "value.txt"
    value=time.perf_counter_ns()-started if timed else int(data.read_text()) if data.exists() else 1
    marker=Path.cwd() / "warmup-marker"
    if sys.argv[1] == "timed-warmup-breach" and not marker.exists():
        marker.write_text("warmed")
        value=0
    with open(os.environ["ACACIA_BENCH_OUTPUT"], "a") as output:
        output.write(json.dumps({"case": "external.timed" if timed else "external.work", "metric": "nanoseconds" if timed else "count", "value": value}) + "\n")
