import sys

from pathlib import Path
from typing import Tuple

ROOT_DIR = Path(__file__).parent.parent
sys.path.append(str(ROOT_DIR))

from util.auth import JWT_check
from util.data_struct import gen_error_msg, gen_ok_msg
from util.runner import run

SCRIPT_NAME = Path(__file__).stem
REQUIRED_PARAMS = ["test_name"]


def main(runner: run) -> Tuple[int, str, dict | list[dict]]:
    return (200, runner.params.get("test_name"), {"info": "ok"})


def run_task(params: dict) -> dict:
    JWT_check()
    run.pre_running_check(params_dict=params, params_needed=REQUIRED_PARAMS)
    runner = run(params_dict=params)
    code, msg, data = runner.dispatch(fn_handle=main)
    if code != 200:
        return gen_error_msg(SCRIPT_NAME, data, code)
    return gen_ok_msg(msg, data)
