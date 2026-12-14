import math


def run_task(params: dict) -> dict:
    values = params.get("numbers")
    if not isinstance(values, list) or not values:
        return {
            "code": 400,
            "msg": "numbers must be a non-empty array",
            "data": {"info": "invalid numbers"},
        }
    if any(isinstance(value, bool) or not isinstance(value, (int, float)) for value in values):
        return {
            "code": 400,
            "msg": "every item in numbers must be a number",
            "data": {"info": "invalid number type"},
        }

    numbers = [float(value) for value in values]
    if not all(math.isfinite(value) for value in numbers):
        return {
            "code": 400,
            "msg": "every item in numbers must be finite",
            "data": {"info": "non-finite number"},
        }

    total = sum(numbers)
    return {
        "code": 200,
        "msg": "ok",
        "data": {
            "count": len(numbers),
            "total": total,
            "minimum": min(numbers),
            "maximum": max(numbers),
            "average": total / len(numbers),
        },
    }
