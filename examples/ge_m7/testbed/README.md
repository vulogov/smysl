# GE-M7's testbed: Train-Ticket on `kind` (M7-P5a)

These are the scripts that deployed and measured Train-Ticket v1.0.0 for RFC SMYSL-10's M7-P5a.
A11 to A13 record what they found. The departures from the stock release are listed in A11-2,
and A12-2 and A13-2 list what changed after A11; the scripts here are at A13's adopted
configuration (A13-4). They target an arm64 host running `kind` inside OrbStack. On an amd64 host, skip `rebase.sh`, and
drop the steps in `tt-deploy.sh` that switch images to the rebased ones and cap the heaps.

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
| `tt-deploy.sh`, `tt-reset.sh` | The stock quick start with A11-2's trims, into namespace `tt`, and its teardown |
| `load.py` | Five users running random flows through the UI's gateway, logging each request |
| `sample.sh`, `hour.sh` | Memory every 30 s, and the one-hour run with snapshots at the start and the end |
| `analyse.py` | A11-3's and A11-4's numbers, from `hour/` |
| `patches/` | Nacos's chart for one standalone replica with its limits; the load generator's `startPlace` key |

The order: create the cluster with `kind.yaml`, then run `node-setup.sh`, the pulls,
`rebase.sh`, `load-images.sh`, `tt-deploy.sh` and `hour.sh`, and finish with `analyse.py hour`.
