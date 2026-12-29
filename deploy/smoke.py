"""Exercise only the disposable local overlay in CI. Never print response bodies."""
import contextlib
import json
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request


def kube(*args, data=None):
    return subprocess.run(
        ["kubectl", *args], check=True, text=True, input=data,
        stdout=subprocess.PIPE,
    ).stdout.strip()


@contextlib.contextmanager
def forward(service="burnout", port=18080, target=80, check="/readyz"):
    proc = subprocess.Popen(
        ["kubectl", "port-forward", f"service/{service}", f"{port}:{target}"],
        stdout=subprocess.DEVNULL,
    )
    try:
        for _ in range(60):
            if proc.poll() is not None:
                raise RuntimeError("port-forward exited early")
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{port}{check}", timeout=2):
                    break
            except OSError:
                time.sleep(0.5)
        else:
            raise RuntimeError("readiness timed out")
        yield
    finally:
        proc.terminate()
        proc.wait(timeout=10)


def request(path, body=None, token=None, status=200):
    headers = {"X-Burnout-Client": "app", "Content-Type": "application/json"}
    if token:
        headers["Authorization"] = "Bearer " + token
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request("http://127.0.0.1:18080/v1/" + path, data, headers)
    try:
        response = urllib.request.urlopen(req, timeout=30)
    except urllib.error.HTTPError as error:
        response = error
    with response:
        assert response.status == status, (path, response.status)
        return json.load(response)


def challenge(email):
    sent = request("auth/code", {"email": email})
    assert sent["expires_in_s"] == 600 and sent["resend_in_s"] == 30
    url = "http://127.0.0.1:18081/emails?" + urllib.parse.urlencode({"to": email})
    with urllib.request.urlopen(url, timeout=5) as inbox:
        message = json.load(inbox)[0]
    code = message["subject"].split()[0]
    assert len(code) == 8 and code.isdigit() and code in message["text"]
    return {"challenge": sent["challenge"], "code": code, "device": "kind"}


def sign_in(email):
    body = challenge(email)
    token = request("auth/verify", body)["token"]
    assert request("auth/verify", body, status=422)["error"]["code"] == "invalid_code"
    return token


def admin(command, *args):
    init = json.loads(kube("get", "deploy/burnout", "-o", "json"))["spec"]["template"]["spec"]
    container = init["initContainers"][0]
    container["args"] = [command, *args]
    job = {
        "apiVersion": "batch/v1", "kind": "Job", "metadata": {"name": command},
        "spec": {"backoffLimit": 1, "template": {"spec": {
            "securityContext": init["securityContext"],
            "automountServiceAccountToken": False, "restartPolicy": "Never",
            "containers": [container],
        }}},
    }
    kube("create", "-f", "-", data=json.dumps(job))
    kube("wait", "--for=condition=complete", "--timeout=90s", f"job/{command}")


for resource in ["statefulset/postgres", "deployment/fake", "deployment/burnout"]:
    kube("rollout", "status", resource, "--timeout=240s")

with forward(), forward("fake", 18081, 8080, "/emails"):
    assert request("config")["sign_in"]
    email = "one@example.org"
    first = sign_in(email)
    change = {
        "kind": "exercise", "id": "same", "base_rev": 0,
        "data": {"id": "same", "name": "Squat", "kind": "bodyweight", "measure": "reps",
                 "muscles": "", "tip": "", "custom": True, "archived": False,
                 "rest_secs": None, "animation_id": None},
    }
    assert request("sync", {"changes": [change]}, first)["results"][0]["status"] == "ok"
    page = request("sync?since=0", token=first)
    records = page["records"]
    assert page["generation"]
    assert len(records) == 1 and records[0]["data"]["name"] == "Squat"
    second = sign_in("two@example.org")
    assert request("sync?since=0", token=second)["records"] == []
    meal = {"text": "toast", "locale": "en"}
    path = "nutrition/estimate"
    assert request(path, meal, first, 402)["error"]["code"] == "entitlement_required"
    admin("grant", email, "estimates", "--days", "1")
    assert request(path, meal, first)["estimate"]["total"]["kcal"] == 200

kube("rollout", "restart", "deployment/burnout")
kube("rollout", "status", "deployment/burnout", "--timeout=240s")
with forward(), forward("fake", 18081, 8080, "/emails"):
    assert request("sync?since=0", token=first) == page
    assert request("sync?since=0", token=second)["records"] == []
    assert request("me", token=first)["estimates"]["used"] == 1
    outstanding = challenge(email)
    admin("after-restore")
    request("me", token=first, status=401)
    request("me", token=second, status=401)
    request("auth/verify", outstanding, status=422)
    fresh = sign_in(email)
    same_cursor = request(f"sync?since={page['cursor']}", token=fresh)
    assert same_cursor["cursor"] == page["cursor"] and not same_cursor["records"]
    assert same_cursor["generation"] != page["generation"]
    assert request("sync?since=0", token=fresh)["records"] == records
    assert request("me", token=fresh)["estimates"]["used"] == 1
print("Account isolation, sync, estimates, restart and restore passed")
