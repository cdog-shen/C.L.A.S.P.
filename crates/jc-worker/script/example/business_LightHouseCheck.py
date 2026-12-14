import sys
import json

from pathlib import Path
from typing import Tuple


ROOT_DIR = Path(__file__).parent.parent
sys.path.append(str(ROOT_DIR))

from util.data_struct import *
from util.auth import *
from util.runner import run
from util import cloud_api
from util import cmdb

# file meta
SCRIPT_NAME = Path(__file__).stem
REQUIRED_PARAMS = []


# main function
def main(runner: run) -> Tuple[int, str, dict | list[dict]]:
    cloud_data = cloud_api.call(
        "tencent_lighthouse_describeinstances",
        "LightHouse-api-user",
        "ap-beijing",
    )

    if cloud_data.get("code", 500) != 200:
        return (
            500,
            "cloud_api",
            {
                "api": "tencent_lighthouse_describeinstances",
                "info": cloud_data.get("data"),
            },
        )

    cloud_data = cloud_data.get("data", {}).get("data")

    for instance in cloud_data.get("InstanceSet", []):
        current_data = cmdb.call(
            cmdb.Operation.query,
            "light_ecs",
            {"instance_name": instance.get("InstanceName")},
        )
        if current_data.get("code", 500) != 200:
            return (
                500,
                "CMDB",
                {
                    "api": "table_get",
                    "info": cloud_data.get("data"),
                },
            )
        current_records = current_data.get("data")
        if not isinstance(current_records, list):
            return (
                500,
                "CMDB",
                {"api": "table_query", "info": "query data is not a record list"},
            )
        if not current_records:
            new_resp = cmdb.call(
                cmdb.Operation.new,
                "light_ecs",
                {
                    "instance_id": instance.get("InstanceId"),
                    "instance_name": instance.get("InstanceName"),
                    "instance_type": None,
                    "bandwidth": f"{instance.get("InternetAccessible").get(
                        "InternetMaxBandwidthOut"
                    )}Mbps",
                    "cloud_account": "LightHouse-api-user",
                    "cloud_name": "tencent",
                    "zone": instance.get("Zone"),
                    "region": "ap-beijing",
                    "image_id": instance.get("BlueprintId"),
                    "os_name": instance.get("OsName"),
                    "os_type": instance.get("PlatformType"),
                    "internet_charge_type": instance.get("InternetAccessible").get(
                        "InternetChargeType"
                    ),
                    "nip": json.dumps(instance.get("PrivateAddresses")),
                    "wip": json.dumps(instance.get("PublicAddresses")),
                    "status": instance.get("InstanceState"),
                    "subnet_id": None,
                    "vpc_id": None,
                    "project": "Normal",
                    "is_link_server": False,
                },
            )
            if new_resp.get("code", 500) != 200:
                return (
                    500,
                    "CMDB",
                    {
                        "api": "table_new",
                        "info": new_resp.get("data"),
                    },
                )
        else:
            update_resp = cmdb.call(
                cmdb.Operation.update,
                "light_ecs",
                {
                    "id": current_records[0].get("id"),
                    "instance_id": instance.get("InstanceId"),
                    "instance_name": instance.get("InstanceName"),
                    "instance_type": None,
                    "bandwidth": instance.get("InternetAccessible").get(
                        "InternetMaxBandwidthOut"
                    ),
                    "cloud_account": "LightHouse-api-user",
                    "cloud_name": "tencent",
                    "zone": instance.get("Zone"),
                    "region": "ap-beijing",
                    "image_id": instance.get("BlueprintId"),
                    "os_name": instance.get("OsName"),
                    "os_type": instance.get("PlatformType"),
                    "internet_charge_type": instance.get("InternetAccessible").get(
                        "InternetChargeType"
                    ),
                    "nip": json.dumps(instance.get("PrivateAddresses")),
                    "wip": json.dumps(instance.get("PublicAddresses")),
                    "status": instance.get("InstanceState"),
                    "subnet_id": None,
                    "vpc_id": None,
                    "project": "Normal",
                    "is_link_server": False,
                },
            )
            if update_resp.get("code", 500) != 200:
                return (
                    500,
                    "CMDB",
                    {
                        "api": "table_update",
                        "info": update_resp.get("data"),
                    },
                )

    return (200, runner.params.get("test_name"), {"info": "ok"})


def run_task(params: dict) -> dict:
    JWT_check()
    run.pre_running_check(params_dict=params, params_needed=REQUIRED_PARAMS)
    runner = run(params_dict=params)
    code, msg, data = runner.dispatch(fn_handle=main)
    if code != 200:
        return gen_error_msg(SCRIPT_NAME, str(data), code)
    return gen_ok_msg(msg, data)
