import json
import os
from enum import Enum

import requests

from util.auth import get_bearer_token, has_credentials, refresh_bearer_token

CMDB_HOST = os.getenv("CMDB_HOST", "127.0.0.1")
CMDB_PORT = os.getenv("CMDB_PORT", "9006")
CMDB_SSL = os.getenv("CMDB_SSL", "disable").lower() == "enable"
DEFAULT_API_ROOT = f"{'https' if CMDB_SSL else 'http'}://{CMDB_HOST}:{CMDB_PORT}/api"
CMDB_API_ROOT = os.getenv("CMDB_API_ROOT", DEFAULT_API_ROOT).rstrip("/")
CMDB_VERIFY = os.getenv("CMDB_VERIFY", "enable").lower() == "enable"
CMDB_CA_BUNDLE = os.getenv("CMDB_CA_BUNDLE") or None
HTTP_TIMEOUT = (
    float(os.getenv("CMDB_CONNECT_TIMEOUT", "3")),
    float(os.getenv("CMDB_READ_TIMEOUT", "30")),
)
QUERY_OPTIONS = {"limit", "offset", "order_by", "order"}


class Operation(str, Enum):
    query = "query"
    new = "new"
    update = "update"
    delete = "delete"


def _request(operation: Operation, payload: dict, token: str) -> requests.Response:
    url = f"{CMDB_API_ROOT}/table/{operation.value}"
    headers = {"Authorization": token}
    try:
        if operation == Operation.query:
            params = dict(payload)
            params["query"] = json.dumps(params["query"], separators=(",", ":"))
            return requests.get(
                url,
                params=params,
                headers=headers,
                verify=CMDB_CA_BUNDLE or CMDB_VERIFY,
                timeout=HTTP_TIMEOUT,
            )
        method = {
            Operation.new: "POST",
            Operation.update: "PATCH",
            Operation.delete: "DELETE",
        }[operation]
        return requests.request(
            method,
            url,
            json=payload,
            headers=headers,
            verify=CMDB_CA_BUNDLE or CMDB_VERIFY,
            timeout=HTTP_TIMEOUT,
        )
    except requests.RequestException as error:
        raise RuntimeError(
            f"CMDB {operation.value} request failed for table {payload['table']}: {error}"
        ) from error


def _response_json(response: requests.Response) -> dict:
    try:
        payload = response.json()
    except ValueError as error:
        raise RuntimeError(
            f"CMDB returned a non-JSON response (HTTP {response.status_code})"
        ) from error
    if not isinstance(payload, dict) or not isinstance(payload.get("code"), int):
        raise RuntimeError(
            f"CMDB returned an invalid MailMan response (HTTP {response.status_code})"
        )
    return payload


def call(
    operation: Operation | str,
    table: str,
    param: dict | None = None,
    *,
    schema: str | None = None,
    options: dict | None = None,
) -> dict:
    operation = Operation(operation)
    if not isinstance(table, str) or not table.strip():
        raise ValueError("table must be a non-empty string")
    if param is None:
        param = {}
    if not isinstance(param, dict):
        raise TypeError("param must be a dict")
    if options is None:
        options = {}
    if not isinstance(options, dict):
        raise TypeError("options must be a dict")
    if operation != Operation.query and options:
        raise ValueError("options are only supported for query operations")
    unknown_options = set(options) - QUERY_OPTIONS
    if unknown_options:
        raise ValueError(f"Unknown query options: {sorted(unknown_options)}")

    payload = {"table": table.strip(), operation.value: param}
    if schema:
        payload["schema"] = schema
    if operation == Operation.query:
        payload.update(options)

    response = _request(operation, payload, get_bearer_token())
    if response.status_code == 401 and has_credentials():
        response = _request(operation, payload, refresh_bearer_token())
    return _response_json(response)
