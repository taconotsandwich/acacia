import json
import os
from pathlib import Path
import shutil
import sys

if sys.argv[1] == "build":
    destination = Path(sys.argv[2])
    destination.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(__file__, destination / "workload.py")
else:
    with open(os.environ["ACACIA_BENCH_OUTPUT"], "a") as output:
        output.write(json.dumps({"case": "external.work", "metric": "count", "value": 1}) + "\n")
