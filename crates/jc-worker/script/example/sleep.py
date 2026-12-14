import math
import time


def run_task(params: dict) -> dict:
    seconds = params.get("seconds", 1)
    if (
        isinstance(seconds, bool)
        or not isinstance(seconds, (int, float))
        or not math.isfinite(seconds)
        or not 0 <= seconds <= 60
    ):
        return {
            "code": 400,
            "msg": "seconds must be a number between 0 and 60",
            "data": {"info": "invalid seconds"},
        }

    started = time.monotonic()
    time.sleep(seconds)
    return {
        "code": 200,
        "msg": "ok",
        "data": {
            "requested_seconds": seconds,
            "elapsed_ms": round((time.monotonic() - started) * 1000, 3),
        },
    }
