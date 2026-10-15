# Runs inside the test Job. Acacia's conformance server deliberately starts
# unready; admit it through its Pod address, then verify the ordinary Service.
import sys
import time
import urllib.error
import urllib.request


def status(url, method="GET"):
    try:
        with urllib.request.urlopen(urllib.request.Request(url, method=method), timeout=3) as response:
            return response.status
    except urllib.error.HTTPError as error:
        return error.code
    except OSError:
        return 0


def wait(url, expected, timeout=60):
    until = time.monotonic() + timeout
    while time.monotonic() < until:
        if status(url) == expected:
            print(f"verified {url}: {expected}", flush=True)
            return
        time.sleep(0.5)
    raise RuntimeError(f"{url} did not return {expected}")


def main():
    pod, service = sys.argv[1:]
    wait(pod + "/health/live", 200)
    wait(pod + "/health/ready", 503)
    if status(pod + "/control/ready", "POST") != 202:
        raise RuntimeError("server rejected readiness admission")
    wait(pod + "/health/ready", 200)
    wait(service + "/health/ready", 200)
    wait(service + "/health/live", 200)
    wait(service + "/metrics", 200)


if __name__ == "__main__":
    main()
