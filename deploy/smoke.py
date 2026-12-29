"""Exercise only the disposable local overlay in CI. Never print response bodies."""
import contextlib
import json
import secrets
import subprocess
import time
import urllib.error
import urllib.request


def kube(*args, data=None):
    return subprocess.run(
        ["kubectl", *args], check=True, text=True, input=data,
        stdout=subprocess.PIPE,
    ).stdout.strip()


@contextlib.contextmanager
def forward():
    proc = subprocess.Popen(
        ["kubectl", "port-forward", "service/burnout", "18080:80"],
        stdout=subprocess.DEVNULL,
    )
    try:
        for _ in range(60):
            if proc.poll() is not None:
                raise RuntimeError("port-forward exited early")
            try:
                with urllib.request.urlopen("http://127.0.0.1:18080/readyz", timeout=2):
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


def register(email):
    return request("auth/register", {
        "email": email, "password": secrets.token_urlsafe(24), "device": "kind",
    })["token"]


def grant(email):
    init = json.loads(kube("get", "deploy/burnout", "-o", "json"))["spec"]["template"]["spec"]
    container = init["initContainers"][0]
    container["args"] = ["grant", email, "estimates", "--days", "1"]
    job = {
        "apiVersion": "batch/v1", "kind": "Job", "metadata": {"name": "grant"},
        "spec": {"backoffLimit": 1, "template": {"spec": {
            "securityContext": init["securityContext"],
            "automountServiceAccountToken": False, "restartPolicy": "Never",
            "containers": [container],
        }}},
    }
    kube("create", "-f", "-", data=json.dumps(job))
    kube("wait", "--for=condition=complete", "--timeout=90s", "job/grant")


for resource in ["statefulset/postgres", "deployment/fake", "deployment/burnout"]:
    kube("rollout", "status", resource, "--timeout=240s")

with forward():
    email = "one@example.org"
    first = register(email)
    change = {
        "kind": "exercise", "id": "same", "base_rev": 0,
        "data": {"id": "same", "name": "Squat", "kind": "bodyweight", "measure": "reps",
                 "muscles": "", "tip": "", "custom": True, "archived": False,
                 "rest_secs": None, "animation_id": None},
    }
    assert request("sync", {"changes": [change]}, first)["results"][0]["status"] == "ok"
    records = request("sync?since=0", token=first)["records"]
    assert len(records) == 1 and records[0]["data"]["name"] == "Squat"
    second = register("two@example.org")
    assert request("sync?since=0", token=second)["records"] == []
    meal = {"text": "toast", "locale": "en"}
    path = "nutrition/estimate"
    assert request(path, meal, first, 402)["error"]["code"] == "entitlement_required"
    grant(email)
    assert request(path, meal, first)["estimate"]["total"]["kcal"] == 200

kube("rollout", "restart", "deployment/burnout")
kube("rollout", "status", "deployment/burnout", "--timeout=240s")
with forward():
    assert request("sync?since=0", token=first)["records"] == records
    assert request("sync?since=0", token=second)["records"] == []
    assert request("me", token=first)["estimates"]["used"] == 1
print("Account isolation, sync, estimates and restart passed")
