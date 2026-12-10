"""One case of M7-P5 (RFC SMYSL-10 A10-1, A10-6, A10-7): a trial from trials/plan.json, or a
pilot or scored case from a list examples/ge_m7/testbed/plan.py writes.

    python case.py <index> [<out-root>]
    python case.py <testbed-*.txt> <index> <out-root>

Every deployment gets maxSurge 0 and maxUnavailable 1 at bring-up (A18-3); logs.csv and k8s/ are
gzipped at the end (A18-5).

Redeploys tt (A16-6), runs the load, applies the plan's changes and its fault on schedule, and
captures the case into <out-root>/TT-M7/<root>_<fault>/1 in RE2's layout: inject_time.txt,
simple_metrics.csv, logs.csv, traces.csv, plus k8s/ (the namespace's objects every 30 s). What
the agent must not see (the plan entry, times, memory, sizes) goes to <out-root>/oracle/.
"""
import csv, json, os, re, subprocess, sys, threading, time, datetime, shutil

W = os.path.dirname(os.path.abspath(__file__))
os.environ["KUBECONFIG"] = os.path.join(W, "kubeconfig")
NODE = "m7p5-control-plane"
NS = "tt"
STEP = 15


def sh(cmd, check=True, **kw):
    r = subprocess.run(cmd, shell=True, capture_output=True, text=True, **kw)
    if check and r.returncode:
        raise RuntimeError(f"{cmd}: {r.stderr.strip()[:400]}")
    return r.stdout


def log(*a):
    print(time.strftime("%H:%M:%S"), *a, flush=True)


def raw(path):
    """GET through the apiserver's service proxy: no port-forward to keep alive."""
    return sh(f"kubectl get --raw '{path}'")


def free_mib():
    return int(sh(f"docker exec {NODE} free -m").split("\n")[1].split()[6])


# ---- bring-up -------------------------------------------------------------------------------

def bring_up():
    s = time.time()
    sh(f"zsh {W}/tt-reset.sh")
    sh(f"cd {W} && TRACING=1 bash tt-deploy.sh > {W}/deploy-case.log 2>&1")
    for d in open(os.path.join(W, "rebased.txt")).read().split():
        if d != "ts-ui-dashboard":
            sh(f"kubectl -n {NS} rollout status deploy/{d} --timeout=25m", check=False)
    while time.time() - s < 1800:
        out = sh(f"kubectl -n {NS} get pods --no-headers")
        bad = [l for l in out.splitlines()
               if l.split()[2] != "Running" or l.split()[1].split("/")[0] != l.split()[1].split("/")[1]]
        if not bad:
            break
        time.sleep(10)
    # A18-3: every rollout stops the old pod first; no template change, so nothing restarts.
    body = json.dumps({"spec": {"strategy": {"type": "RollingUpdate",
                                             "rollingUpdate": {"maxSurge": 0, "maxUnavailable": 1}}}})
    for d in sh(f"kubectl -n {NS} get deploy -o name").split():
        sh(f"kubectl -n {NS} patch {d} --type=strategic -p '{body}'")
    return time.time() - s


# ---- changes and faults ---------------------------------------------------------------------

def patch(dep, body):
    sh(f"kubectl -n {NS} patch deployment {dep} --type=strategic -p '{json.dumps(body)}'")


def container(dep):
    return {"name": dep}


def apply_benign(dep, kind):
    if kind == "replicas-2":
        sh(f"kubectl -n {NS} scale deployment {dep} --replicas=2")
    elif kind == "env-unused":
        patch(dep, {"spec": {"template": {"spec": {"containers": [
            {**container(dep), "env": [{"name": "FEATURE_TOGGLE", "value": "off"}]}]}}}})
    elif kind == "request-cpu":
        patch(dep, {"spec": {"template": {"spec": {"containers": [
            {**container(dep), "resources": {"requests": {"cpu": "200m"}}}]}}}})
    elif kind == "pull-policy":
        patch(dep, {"spec": {"template": {"spec": {"containers": [
            {**container(dep), "imagePullPolicy": "Never"}]}}}})
    else:
        raise ValueError(kind)


def working_set_mib(dep):
    j = json.loads(sh(f"docker exec {NODE} crictl stats -o json --label io.kubernetes.pod.namespace={NS}"))
    v = [int(s["memory"]["workingSetBytes"]["value"]) for s in j["stats"]
         if s["attributes"]["metadata"]["name"] == dep]
    return max(v) >> 20


CHAOS_NS = "chaos-mesh"


def chaos(kind, name, root, spec):
    body = {"apiVersion": "chaos-mesh.org/v1alpha1", "kind": kind,
            "metadata": {"name": name, "namespace": CHAOS_NS},
            "spec": {"mode": "one", "selector": {"namespaces": [NS], "labelSelectors": {"app": root}},
                     "duration": "10m", **spec}}
    p = subprocess.run("kubectl apply -f -", shell=True, input=json.dumps(body), capture_output=True, text=True)
    if p.returncode:
        raise RuntimeError(p.stderr)


def apply_fault(fault, root):
    """Returns what was applied, for the oracle."""
    if fault == "cpu-limit":
        patch(root, {"spec": {"template": {"spec": {"containers": [
            {**container(root), "resources": {"limits": {"cpu": "100m"}}}]}}}})
        return {"limits.cpu": "100m"}
    if fault == "mem-limit":
        ws = working_set_mib(root); lim = int(ws * 0.7)
        patch(root, {"spec": {"template": {"spec": {"containers": [
            {**container(root), "resources": {"requests": {"memory": f"{lim}Mi"},
                                              "limits": {"memory": f"{lim}Mi"}}}]}}}})
        return {"working_set_mib": ws, "requests.memory": f"{lim}Mi", "limits.memory": f"{lim}Mi"}
    if fault == "db-port":
        sec = json.loads(sh(f"kubectl -n {NS} get deploy {root} -o json"))["spec"]["template"]["spec"]["containers"][0]
        name = [e["secretRef"]["name"] for e in sec.get("envFrom", []) if "secretRef" in e][0]
        keys = json.loads(sh(f"kubectl -n {NS} get secret {name} -o json"))["data"].keys()
        var = [k for k in keys if k.endswith("_MYSQL_PORT")][0]
        patch(root, {"spec": {"template": {"spec": {"containers": [
            {**container(root), "env": [{"name": var, "value": "3307"}]}]}}}})
        return {var: "3307"}
    if fault == "probe":
        c = json.loads(sh(f"kubectl -n {NS} get deploy {root} -o json"))["spec"]["template"]["spec"]["containers"][0]
        port = c["readinessProbe"]["tcpSocket"]["port"] + 1
        patch(root, {"spec": {"template": {"spec": {"containers": [
            {**container(root), "readinessProbe": {"tcpSocket": {"port": port}}}]}}}})
        return {"readinessProbe.tcpSocket.port": port}
    if fault == "replicas-0":
        sh(f"kubectl -n {NS} scale deployment {root} --replicas=0")
        return {"replicas": 0}
    if fault == "stress-cpu":
        chaos("StressChaos", "m7-trial", root, {"stressors": {"cpu": {"workers": 2, "load": 100}}})
        return {"stressors.cpu": {"workers": 2, "load": 100}, "duration": "10m"}
    if fault == "net-delay":
        chaos("NetworkChaos", "m7-trial", root, {"action": "delay", "delay": {"latency": "200ms"}})
        return {"delay": "200ms", "duration": "10m"}
    if fault == "net-loss":
        chaos("NetworkChaos", "m7-trial", root, {"action": "loss", "loss": {"loss": "30"}})
        return {"loss": "30%", "duration": "10m"}
    raise ValueError(fault)


def clear_chaos():
    sh(f"kubectl -n {CHAOS_NS} delete stresschaos,networkchaos --all --wait=false", check=False)


# ---- capture --------------------------------------------------------------------------------

class Capture:
    def __init__(self, case_dir, run_dir):
        self.case_dir, self.run_dir = case_dir, run_dir
        self.spans = {}            # spanID -> row
        self.logs = {}             # (pod, ts, line) -> row
        self.trace_upto = None     # µs
        self.log_upto = {}         # pod -> RFC3339
        self.stop = threading.Event()
        self.mem = []              # (t, free MiB)
        self.errors = []
        os.makedirs(os.path.join(case_dir, "k8s"), exist_ok=True)

    def snap_k8s(self):
        t = int(time.time())
        out = sh(f"kubectl -n {NS} get deployments,replicasets,pods,services,configmaps -o json")
        with open(os.path.join(self.case_dir, "k8s", f"{t}.json"), "w") as f:
            f.write(out)

    def export_traces(self, until_s):
        start = self.trace_upto
        end = int(until_s * 1e6)
        while start < end:
            e = min(start + 60_000_000, end)
            j = json.loads(raw(f"/api/v1/namespaces/obs/services/jaeger:16686/proxy/api/traces"
                               f"?service=ts-gateway-service&start={start}&end={e}&limit=5000"))
            n = 0
            for t in j.get("data") or []:
                procs = {k: v["serviceName"] for k, v in t["processes"].items()}
                for s in t["spans"]:
                    if s["spanID"] in self.spans:
                        continue
                    tags = {x["key"]: x["value"] for x in s.get("tags", [])}
                    code = tags.get("http.response.status_code", tags.get("http.status_code", 0))
                    err = 1 if tags.get("error") in (True, "true") or tags.get("otel.status_code") == "ERROR" else 0
                    parent = next((r["spanID"] for r in s.get("references", []) if r["refType"] == "CHILD_OF"), "0")
                    self.spans[s["spanID"]] = [
                        t["traceID"], s["spanID"], procs[s["processID"]], tags.get("http.request.method", ""),
                        s["operationName"], s["startTime"] // 1000, s["startTime"], s["duration"], code, parent,
                        tags.get("span.kind", ""), err]
                    n += 1
            if len(j.get("data") or []) >= 5000:
                self.errors.append(f"trace chunk {start} hit the limit")
            start = e
        self.trace_upto = end

    def export_logs(self):
        pods = json.loads(sh(f"kubectl -n {NS} get pods -o json"))["items"]
        now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        for p in pods:
            name = p["metadata"]["name"]
            ctr = p["spec"]["containers"][0]["name"]
            since = self.log_upto.get(name)
            arg = f"--since-time={since}" if since else ""
            out = sh(f"kubectl -n {NS} logs {name} -c {ctr} --timestamps {arg}", check=False)
            for line in out.splitlines():
                ts, _, msg = line.partition(" ")
                k = (name, ts, msg)
                if k in self.logs or not msg:
                    continue
                try:
                    dt = datetime.datetime.fromisoformat(ts.replace("Z", "+00:00"))
                except ValueError:
                    continue
                ns = int(dt.timestamp()) * 1_000_000_000 + dt.microsecond * 1000
                self.logs[k] = [ns, ctr, msg]
            self.log_upto[name] = now

    def loop(self):
        """k8s/ and memory every 30 s, logs every 60 s (a pod a rollout replaces takes its logs
        with it), traces every 5 min (Jaeger holds about 11, A16-5)."""
        last5 = time.time(); tick = 0
        while not self.stop.is_set():
            try:
                self.snap_k8s()
                self.mem.append((int(time.time()), free_mib()))
                if tick % 2 == 0:
                    self.export_logs()
                if time.time() - last5 >= 300:
                    self.export_traces(time.time() - 30)
                    last5 = time.time()
            except Exception as e:      # recorded, the capture goes on
                self.errors.append(f"{int(time.time())} {e}")
            tick += 1
            self.stop.wait(30)

    def prom(self, q, t0, t1):
        from urllib.parse import quote
        j = json.loads(raw(f"/api/v1/namespaces/obs/services/prometheus:9090/proxy/api/v1/query_range"
                           f"?query={quote(q)}&start={t0}&end={t1}&step={STEP}"))
        return j["data"]["result"]

    def write(self, t0, t1, inject):
        cd = self.case_dir
        open(os.path.join(cd, "inject_time.txt"), "w").write(f"{inject}\n")
        # metrics: Prometheus per pod, summed by its workload; spans by service, per STEP
        sel = f'namespace="{NS}",container!="",container!="POD"'
        cols = {}

        def owner(pod, ctr):
            """The workload's name: a Deployment's pod loses its two hash suffixes, a StatefulSet's
            its ordinal; a container not named after its workload is appended (tsdb-mysql-xenon)."""
            m = re.match(r"^(.*)-[a-z0-9]{8,10}-[a-z0-9]{5}$", pod) or re.match(r"^(.*)-\d+$", pod)
            base = m.group(1) if m else pod
            return base if ctr == base else f"{base}-{ctr}"
        for metric, q in (("cpu", f"rate(container_cpu_usage_seconds_total{{{sel}}}[1m])"),
                          ("mem", f"container_memory_working_set_bytes{{{sel}}}")):
            for r in self.prom(q, t0, t1):
                svc = owner(r["metric"].get("pod", ""), r["metric"].get("container", ""))
                c = cols.setdefault(f"{svc}_{metric}", {})
                for ts, v in r["values"]:
                    c[int(ts)] = c.get(int(ts), 0.0) + float(v)
        buckets = {}
        for row in self.spans.values():
            if row[10] != "server":
                continue
            b = (row[5] // 1000) // STEP * STEP
            if t0 <= b <= t1:
                buckets.setdefault((row[2], b), []).append((row[7], row[8], row[11]))
        for (svc, b), v in buckets.items():
            d = sorted(x[0] for x in v)
            cols.setdefault(f"{svc}_latency-50", {})[b] = d[len(d) // 2] / 1000
            cols.setdefault(f"{svc}_latency-90", {})[b] = d[int(0.9 * (len(d) - 1))] / 1000
            cols.setdefault(f"{svc}_workload", {})[b] = len(v) / STEP
            errs = sum(1 for x in v if (isinstance(x[1], int) and x[1] >= 500) or x[2])
            cols.setdefault(f"{svc}_error", {})[b] = errs / len(v)
        names = sorted(cols)
        times = sorted({t for c in cols.values() for t in c})
        with open(os.path.join(cd, "simple_metrics.csv"), "w", newline="") as f:
            w = csv.writer(f); w.writerow(["time"] + names)
            for t in times:
                w.writerow([t] + [("%.6g" % cols[n][t]) if t in cols[n] else "" for n in names])
        with open(os.path.join(cd, "traces.csv"), "w", newline="") as f:
            w = csv.writer(f)
            w.writerow(["time", "traceID", "spanID", "serviceName", "methodName", "operationName",
                        "startTimeMillis", "startTime", "duration", "statusCode", "parentSpanID"])
            for r in sorted(self.spans.values(), key=lambda r: r[6]):
                if t0 * 1000 <= r[5] <= t1 * 1000:
                    w.writerow([r[5] // 1000] + r[:10])
        with open(os.path.join(cd, "logs.csv"), "w", newline="") as f:
            w = csv.writer(f); w.writerow(["time", "timestamp", "container_name", "message"])
            for r in sorted(self.logs.values()):
                if t0 * 1e9 <= r[0] <= t1 * 1e9:
                    w.writerow([r[0] // 1_000_000_000] + r)
        for s in os.listdir(os.path.join(cd, "k8s")):
            if not (t0 <= int(s.split(".")[0]) <= t1):
                os.remove(os.path.join(cd, "k8s", s))


def size(path):
    if os.path.isfile(path):
        return os.path.getsize(path)
    return sum(os.path.getsize(os.path.join(d, f)) for d, _, fs in os.walk(path) for f in fs)


def compress(case_dir):
    """A18-5: gzip logs.csv and each k8s/ snapshot, in place."""
    k = os.path.join(case_dir, "k8s")
    sh(f"gzip -6 '{os.path.join(case_dir, 'logs.csv')}'")
    sh(f"find '{k}' -name '*.json' -exec gzip -6 {{}} +")


# ---- the case -------------------------------------------------------------------------------

# A10-7 and A17-2's timeline, as trials/plan.json states it.
TIMELINE = {"bring_up": "tt-reset, TRACING=1 tt-deploy, all Ready", "warm_up": 5,
            "t0_to_inject": 30, "inject_to_end": 20}


def plan_txt(path):
    """A case list as examples/ge_m7/testbed/plan.py writes it, in trials/plan.json's shape."""
    cases = []
    for l in open(path):
        l = l.strip()
        if not l or l.startswith("#"):
            continue
        kind, fault, root, *chs = l.split()
        changes = [{"at_min": int(m), "service": s, "kind": k}
                   for m, s, k in (c.split(":") for c in chs)]
        cases.append({"kind": kind, "fault": fault, "root": root, "changes": changes})
    return {"source": os.path.abspath(path), "timeline_min": TIMELINE, "cases": cases}


def main():
    # case.py I [OUT]: trials/plan.json's case I. case.py FILE I OUT: a testbed-*.txt list's.
    if sys.argv[1].isdigit():
        i = int(sys.argv[1])
        out = sys.argv[2] if len(sys.argv) > 2 else os.path.join(W, "trials")
        plan = json.load(open(os.path.join(W, "trials", "plan.json")))
    else:
        plan = plan_txt(sys.argv[1])
        i = int(sys.argv[2])
        out = sys.argv[3]
    c = plan["cases"][i]
    rel = f"{c['root']}_{c['fault']}/1"
    case_dir = os.path.join(out, "TT-M7", rel)
    run_dir = os.path.join(out, "oracle", rel)
    for d in (case_dir, run_dir):
        shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    started = time.time()
    clear_chaos()
    log(f"case {i}: {rel}; bring-up")
    up = bring_up()
    free_up = free_mib()
    log(f"ready in {up:.0f} s, {free_up} MiB free")
    tl = plan["timeline_min"]
    total = (tl["warm_up"] + tl["t0_to_inject"] + tl["inject_to_end"]) * 60 + 60
    load = subprocess.Popen([os.path.join(W, "venv/bin/python"), os.path.join(W, "load.py"),
                             "http://localhost:32677", "5", str(total), os.path.join(run_dir, "requests.csv")],
                            cwd=W, stdout=open(os.path.join(run_dir, "load.log"), "w"), stderr=subprocess.STDOUT)
    time.sleep(tl["warm_up"] * 60)
    t0 = int(time.time()); inject = t0 + tl["t0_to_inject"] * 60; t1 = inject + tl["inject_to_end"] * 60
    cap = Capture(case_dir, run_dir); cap.trace_upto = t0 * 1_000_000
    th = threading.Thread(target=cap.loop, daemon=True); th.start()
    applied = []
    for ch in c["changes"]:
        at = t0 + ch["at_min"] * 60
        time.sleep(max(0, at - time.time()))
        apply_benign(ch["service"], ch["kind"]); applied.append({**ch, "t": int(time.time())})
        log(f"change {ch['kind']} on {ch['service']}")
    time.sleep(max(0, inject - time.time()))
    fault = apply_fault(c["fault"], c["root"]); inject_real = int(time.time())
    log(f"fault {c['fault']} on {c['root']}: {fault}")
    time.sleep(max(0, t1 - time.time()))
    cap.stop.set(); th.join()
    time.sleep(20)
    cap.export_traces(t1 + 15); cap.export_logs(); cap.snap_k8s()
    load.terminate(); load.wait()
    clear_chaos()
    cap.write(t0, t1, inject_real)
    raw_sizes = {f: size(os.path.join(case_dir, f)) for f in os.listdir(case_dir)}
    compress(case_dir)
    oracle = {"index": i, "rel": rel, **c, "changes_applied": applied, "fault_applied": fault,
              "t0": t0, "inject": inject_real, "t1": t1, "bring_up_s": round(up), "free_mib_ready": free_up,
              "free_mib_min": min(m for _, m in cap.mem) if cap.mem else None,
              "free_mib": cap.mem, "capture_s": int(time.time() - started),
              "size_raw_bytes": raw_sizes, "size_bytes": {f: size(os.path.join(case_dir, f)) for f in os.listdir(case_dir)},
              "spans": len(cap.spans), "log_lines": len(cap.logs), "errors": cap.errors}
    json.dump(oracle, open(os.path.join(run_dir, "case.json"), "w"), indent=1)
    log(f"done: {oracle['capture_s']} s, {sum(oracle['size_bytes'].values()) >> 20} MiB, "
        f"min free {oracle['free_mib_min']} MiB, errors {len(cap.errors)}")


if __name__ == "__main__":
    main()
