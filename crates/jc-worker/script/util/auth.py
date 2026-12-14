import os
import time

import requests

WATCHMAN_HOST = os.getenv("WATCHMAN_HOST", "127.0.0.1")
WATCHMAN_PORT = os.getenv("WATCHMAN_PORT", "8000")
WATCHMAN_SSL = os.getenv("WATCHMAN_SSL", "disable").lower() == "enable"
WATCHMAN_VERIFY = os.getenv("WATCHMAN_VERIFY", "enable").lower() == "enable"
WATCHMAN_API_ROOT = os.getenv("WATCHMAN_API_ROOT", "/km/watchman")
LOGIN_URL = f"{'https' if WATCHMAN_SSL else 'http'}://{WATCHMAN_HOST}:{WATCHMAN_PORT}{WATCHMAN_API_ROOT}/api/auth/login"
HTTP_TIMEOUT = (3, 15)
JWT = os.getenv("WATCHMAN_JWT") or None


def _normalize_token(token: str | None) -> str | None:
    if not token or not token.strip():
        return None
    token = token.strip()
    return token if token.startswith("Bearer ") else f"Bearer {token}"


def has_credentials() -> bool:
    return bool(os.getenv("OP_USERNAME")) and bool(os.getenv("OP_PASSWD"))


def login() -> str:
    global JWT

    username = os.getenv("OP_USERNAME")
    password = os.getenv("OP_PASSWD")
    if not username or not password:
        raise RuntimeError(
            "Set WATCHMAN_JWT or both OP_USERNAME and OP_PASSWD for Watchman authentication"
        )

    last_error = "unknown login failure"
    for attempt in range(3):
        try:
            response = requests.post(
                LOGIN_URL,
                json={"username": username, "passwd": password},
                verify=WATCHMAN_VERIFY,
                timeout=HTTP_TIMEOUT,
            )
            payload = response.json()
        except (requests.RequestException, ValueError) as error:
            last_error = str(error)
        else:
            if not isinstance(payload, dict):
                last_error = "login response is not a JSON object"
            elif response.status_code == 200 and payload.get("code") == 200:
                data = payload.get("data")
                token = data.get("token") if isinstance(data, dict) else None
                if not isinstance(token, str) or not token.strip():
                    raise RuntimeError("Watchman login response is missing a token")
                bearer = _normalize_token(token)
                if bearer is None:
                    raise RuntimeError("Watchman login response is missing a token")
                JWT = bearer
                os.environ["WATCHMAN_JWT"] = bearer
                return bearer
            else:
                last_error = (
                    f"HTTP {response.status_code}, response code {payload.get('code', 'unknown')}"
                )

        if attempt < 2:
            time.sleep(0.1 * (attempt + 1))

    raise RuntimeError(f"Watchman login failed: {last_error}")


def get_bearer_token() -> str:
    global JWT

    token = _normalize_token(os.getenv("WATCHMAN_JWT"))
    if token:
        JWT = token
        return token
    return login()


def refresh_bearer_token() -> str:
    global JWT

    JWT = None
    os.environ.pop("WATCHMAN_JWT", None)
    return login()


def JWT_check() -> str:
    return get_bearer_token()
