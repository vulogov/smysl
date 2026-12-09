# `smysl bench` baselines

One file per release and machine, written at a release cut (RFC SMYSL-11 §4.5, READINESS §6):
`smysl bench --size l --workload all --out FILE` on the release machine, compared with
`--against` the previous release's file from the same machine, then committed here.

A file is named `<version>-<os>-<arch>-<cpu>-<cores>c-<memory>.json`, from its own fingerprint:
the version, then the fields `--against` requires to agree before it compares two results (OS,
architecture, CPU, cores and memory; the build profile is always `release`). A cut compares
only files whose names agree after the version.

To compare a new run without running it twice, save it with `--out` and read it back with
`smysl bench --from NEW --against OLD`. To size a deployment from a committed baseline,
`smysl bench --from FILE --estimate DEPLOYMENT`.

| File | Commit | Taken | Notes |
|---|---|---|---|
| `1.22.0-macos-aarch64-apple-m5-pro-18c-24gib.json` | `6492b99` | 2026-12-09, 35 min, 4.1 GB resident | The first baseline; nothing to compare against (RFC SMYSL-11 A4-10). |
