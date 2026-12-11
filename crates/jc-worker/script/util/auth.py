import requests
import os

WATCHMAN_HOST = os.getenv("WATCHMAN_HOST", "127.0.0.1")
WATCHMAN_PORT = os.getenv("WATCHMAN_PORT", 8000)
WATCHMAN_SSL = os.getenv("WATCHMAN_SSL", "disable").lower() == "enable"
WATCHMAN_VERIFY = os.getenv("WATCHMAN_VERIFY", "disable").lower() == "enable"
WATCHMAN_API_ROOT = os.getenv("WATCHMAN_API_ROOT", "/km/watchman")
CHECK_URL = f"{'https' if WATCHMAN_SSL else 'http'}://{WATCHMAN_HOST}:{WATCHMAN_PORT}{WATCHMAN_API_ROOT}/api/auth/me/2"
LOGIN_URL = f"{'https' if WATCHMAN_SSL else 'http'}://{WATCHMAN_HOST}:{WATCHMAN_PORT}{WATCHMAN_API_ROOT}/api/auth/login"
OP_USERNAME = os.getenv("OP_USERNAME", "script_caller")
OP_PASSWD = os.getenv("OP_PASSWD", "script_caller")
JWT = os.getenv("WATCHMAN_JWT")
HTTP_TIMEOUT = (3, 15)


def login():
    global JWT
    count = 0
    while True:
        payload = {"username": f"{OP_USERNAME}", "passwd": f"{OP_PASSWD}"}
        headers = {"content-type": "application/json"}

        response = requests.request(
            "POST", LOGIN_URL, json=payload, headers=headers, verify=WATCHMAN_VERIFY,
            timeout=HTTP_TIMEOUT,
        )
        try:
            resp_json = response.json()
        except Exception as e:
            raise Exception(f"login error, not json response {response.text}") from e

        if resp_json.get("code", 500) != 200:
            count += 1
            if count > 3:
                raise Exception(f"login error {resp_json}")
            else:
                continue

        elif resp_json.get("code", 500) == 200:
            jwt_str = f"Bearer {resp_json.get('data').get('token')}"
            os.environ["WATCHMAN_JWT"] = jwt_str
            JWT = jwt_str
            break


def JWT_check():
    global JWT
    count = 0

    while True:
        if JWT is None:
            login()

        headers = {"Authorization": f"{JWT}"}

        response = requests.request(
            "GET", CHECK_URL, headers=headers, verify=WATCHMAN_VERIFY,
            timeout=HTTP_TIMEOUT,
        )
        resp_status = response.status_code

        if resp_status != 200:
            count += 1
            if count > 3:
                raise Exception(
                    f"Check error: status={resp_status}, body={response.text}"
                )
            else:
                JWT = None
                os.environ["WATCHMAN_JWT"] = ""
                continue

        elif resp_status == 200:
            break

if __name__ == "main":
    JWT_check()
