import json


class run:
    @staticmethod
    def pre_running_check(params_dict: str | dict, params_needed: list[str]):
        if isinstance(params_dict, str):
            params_dict = json.loads(params_dict)
        if not isinstance(params_dict, dict):
            raise TypeError("Task params must be a JSON object")

        for key in params_needed:
            if (
                not bool(params_dict.get(key, None))
                and params_dict.get(key, None) != 0
            ):
                raise ValueError(f"Error: Need parameter ({key})")

    def __init__(self, params_dict: str | dict):
        self.params = json.loads(params_dict) if isinstance(params_dict, str) else params_dict

    def dispatch(self, fn_handle):
        return fn_handle(self)
