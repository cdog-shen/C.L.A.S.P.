def gen_error_msg(
    script_name: str,
    error_info: str,
    code: int = 500,
) -> dict:
    return {
        "code": code,
        "msg": f"Error on running {script_name}",
        "data": {"info": error_info},
    }


def gen_trace_msg(
    script_name: str,
    trace_info: str,
    code: int = 500,
) -> dict:
    return {
        "code": code,
        "msg": f"Error on running {script_name}",
        "data": {"traceback": trace_info},
    }


def gen_ok_msg(msg: str, data: dict | list[dict]) -> dict:
    return {
        "code": 200,
        "msg": msg,
        "data": data,
    }
