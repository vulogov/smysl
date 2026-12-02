# GE-M7's testbed: Train-Ticket on `kind` (M7-P5a)

These are the scripts that deployed and measured Train-Ticket v1.0.0 for RFC SMYSL-10's M7-P5a.
A11 to A16 record what they found. The departures from the stock release are listed in A11-2,
and A12-2 and A13-2 list what changed after A11; the scripts here are at A13's adopted
configuration (A13-4). A14-2 adds the capture stack, with the OpenTelemetry Java agent as the
tracer, since v1.0.0 has no built-in tracing. A16 keeps only the agent's instrumentations that
carry requests between services, to MySQL and through RabbitMQ, and caps Jaeger at 5,000
traces; with a fresh deployment for every case, that is the configuration the stage adopts
(A16-6). The scripts target an arm64 host running `kind` inside OrbStack. On an amd64 host,
skip `rebase.sh`, and drop the steps in `tt-deploy.sh` that switch images to the rebased ones
and cap the heaps.

The scripts find their files beside themselves, so run them from a work directory outside the
repository. `setup.sh <workdir>` copies them there, clones Train-Ticket (`v1.0.0`, `fa8d9ef`)
and FDSE's `train-ticket-auto-query` (`9d5bc2d`), applies `patches/`, and builds the load
generator's virtualenv. Every download goes through `setup.sh` and the two pull scripts.

| File | What it does |
|---|---|
| `kind.yaml` | One control-plane node, with NodePort 32677 (the UI) mapped to the host |
| `node-setup.sh` | containerd's `LimitNOFILE=1048576` drop-in, then restarts containerd and kubelet |
| `images.txt` | The 52 images |
| `host-images.txt`, `pull.sh` | The Java services' and Nacos's amd64 images, onto the host for `rebase.sh` |
| `node-pull.sh` | The infrastructure images and the four non-Java services, into the node with `ctr` |
| `rebase.sh`, `nacos.Dockerfile` | Rebuilds the Java images and Nacos onto `eclipse-temurin:8-jre`, and the UI onto arm64 OpenResty; writes `rebased.txt` |
| `load-images.sh` | The rebuilt images, into the node through an archive |
| `mysql-values.yaml` | MySQL's bounded `node.cnf` |
| `tt-deploy.sh`, `tt-reset.sh` | The stock quick start with A11-2's trims, into namespace `tt`, and its teardown; with `TRACING=1`, the deployments start at 0 replicas, get the agent, and scale up 8 at a time |
| `obs.yaml` | The capture stack in namespace `obs`: Jaeger in memory, and Prometheus scraping cAdvisor (A14-2) |
| `tracing.sh` | The OpenTelemetry Java agent, through an init container, in the 41 rebased Java services, with A16-2's instrumentations only |
| `stack-up.sh` | A clean `tt`, the capture stack, `TRACING=1 tt-deploy.sh`, then Ready, idle memory, a trial, and Jaeger's and Prometheus's counts |
| `chaos-up.sh`, `chaos-values.yaml` | Chaos Mesh 2.8.8 for A10-7's D cases: one controller and the daemon on kind's containerd, no dashboard or DNS server |
| `load.py` | Five users running random flows through the UI's gateway, logging each request |
| `sample.sh`, `hour.sh` | Memory every 30 s, and the one-hour run with snapshots at the start and the end |
| `soak.sh` | The soak, 4 h by default, with every container's stats every 30 min, into `soak/` (A14 to A16) |
| `analyse.py` | A11-3's and A11-4's numbers, from `hour/` or `soak/` |
| `plan.py` | Writes `fixtures/ge_m7/testbed-cases.txt` (the 90 scored cases, A10-8) and `testbed-pilot.txt` (the pilot's 6) |
| `case.py` | One case: a fresh deployment with A18-3's rollout strategy, the load, the changes and the fault on schedule, then the capture in RE2's layout plus `k8s/`, gzipped (A18-5); what the agent must not see goes to `oracle/` |
| `pilot.sh` | `case.py` over the pilot's 6 cases, one after another, into `pilot/` |
| `patches/` | Nacos's chart for one standalone replica with its limits; the load generator's `startPlace` key |

The order: create the cluster with `kind.yaml`, then run `node-setup.sh`, the pulls,
`rebase.sh`, `load-images.sh`, `tt-deploy.sh` and `hour.sh`, and finish with `analyse.py hour`.
With the capture stack, run `stack-up.sh` in place of `tt-deploy.sh`, then `soak.sh` and
`analyse.py soak`. `stack-up.sh` pulls Jaeger, Prometheus and the agent's image into the node.
For the fault cases, run `chaos-up.sh` once; it needs `helm`.
For a pilot or scored case, run `case.py <testbed-*.txt> <index> <out>`; the pilot is
`pilot.sh <path to testbed-pilot.txt>`. `case.py` also needs Chaos Mesh and the capture stack up.
