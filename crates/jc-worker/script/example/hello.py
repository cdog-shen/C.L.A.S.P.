def run_task(params: dict) -> dict:
    name = params.get("name", "C.L.A.S.P.")
    if not isinstance(name, str) or not name.strip():
        return {
            "code": 400,
            "msg": "name must be a non-empty string",
            "data": {"info": "invalid name"},
        }

    name = name.strip()
    print(f"example.hello: generated a greeting for {name}")
    return {
        "code": 200,
        "msg": "ok",
        "data": {"greeting": f"Hello, {name}!"},
    }
