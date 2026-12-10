"""M7-P5's case scripts (RFC SMYSL-10 A10-7, A10-8, A18-13).

Writes fixtures/ge_m7/testbed-cases.txt, the 90 scored cases, seeded 20261128 as A10-8 says, and
fixtures/ge_m7/testbed-pilot.txt, the pilot's 6 (4 C, one per type, and 2 D), seeded 20261201
apart from them, as M7-P2's pilot was apart from the sample. Both are committed before the pilot.

A line is one case: kind, fault, root, then its benign changes as minute:service:change, the
minutes counted from t0, the fault at minute 30.

    C db-port ts-food-service 4:ts-user-service:replicas-2 11:ts-seat-service:env-unused

Roots are drawn per type without repeats, from the 29 services the load reaches (A11); the DB
port's from the 21 of them with a MySQL secret. Cases are listed round-robin by type, the order
they are captured in, so that the machine's drift over the run falls on every type alike.
"""
import os
import random
import sys

POOL = """ts-delivery-service ts-execute-service ts-station-food-service ts-payment-service ts-rebook-service
ts-train-food-service ts-consign-price-service ts-assurance-service ts-user-service ts-contacts-service
ts-preserve-other-service ts-cancel-service ts-config-service ts-preserve-service ts-price-service
ts-consign-service ts-train-service ts-security-service ts-food-service ts-station-service ts-route-service
ts-travel2-service ts-inside-payment-service ts-basic-service ts-travel-service ts-seat-service
ts-order-other-service ts-order-service ts-gateway-service""".split()
# The services of POOL whose deployment reads a `<NAME>_MYSQL_PORT` from a secret.
DB = """ts-delivery-service ts-station-food-service ts-payment-service ts-train-food-service
ts-consign-price-service ts-assurance-service ts-user-service ts-contacts-service ts-config-service
ts-price-service ts-consign-service ts-train-service ts-security-service ts-food-service
ts-station-service ts-route-service ts-travel2-service ts-inside-payment-service ts-travel-service
ts-order-other-service ts-order-service""".split()
assert len(POOL) == 29 and len(DB) == 21 and set(DB) <= set(POOL)

C_TYPES = ["cpu-limit", "mem-limit", "db-port", "replicas-0"]  # A18-13: the probe is dropped
D_TYPES = ["stress-cpu", "net-delay", "net-loss"]
BENIGN = ["replicas-2", "env-unused", "request-cpu", "pull-policy"]


def script(rnd, kind, root):
    """The benign changes: 3 to 5 changes in the 30 minutes before the fault (A10-7), on
    services other than the root and each other, at least 3 minutes apart, from minute 2 to 26.
    In a C case the fault is one of them."""
    n = rnd.randint(3, 5)
    nb = n - 1 if kind == "C" else n
    others = rnd.sample([s for s in POOL if s != root], nb)
    while True:
        mins = sorted(rnd.sample(range(2, 27), nb))
        if all(b - a >= 3 for a, b in zip(mins, mins[1:])):
            break
    return [(m, s, rnd.choice(BENIGN)) for m, s in zip(mins, others)]


def roots(rnd, fault, n):
    pool = DB if fault == "db-port" else POOL
    return rnd.sample(pool, n)


def line(kind, fault, root, changes):
    return " ".join([kind, fault, root] + [f"{m}:{s}:{c}" for m, s, c in changes])


def scored():
    rnd = random.Random(20261128)
    per = [("C", f, 15) for f in C_TYPES] + [("D", f, 10) for f in D_TYPES]
    drawn = {f: roots(rnd, f, n) for _, f, n in per}
    out = []
    for i in range(15):
        for kind, f, n in per:
            if i < n:
                root = drawn[f][i]
                out.append(line(kind, f, root, script(rnd, kind, root)))
    assert len(out) == 90
    return out


def pilot():
    rnd = random.Random(20261201)
    types = [("C", f) for f in C_TYPES] + [("D", f) for f in rnd.sample(D_TYPES, 2)]
    used = set()
    out = []
    for kind, f in types:
        root = rnd.choice([s for s in (DB if f == "db-port" else POOL) if s not in used])
        used.add(root)
        out.append(line(kind, f, root, script(rnd, kind, root)))
    return out


HEAD = """# RFC SMYSL-10 {what}, written by examples/ge_m7/testbed/plan.py (seed {seed}).
# kind fault root [minute:service:change ...]; minutes from t0, the fault at minute 30.
"""


def main():
    fx = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
        os.path.dirname(os.path.abspath(__file__)), "..", "..", "..", "fixtures", "ge_m7")
    for name, what, seed, lines in [
        ("testbed-cases.txt", "A10-8: M7-P5c's 90 scored cases", 20261128, scored()),
        ("testbed-pilot.txt", "A10-13: M7-P5b's pilot, 4 C and 2 D", 20261201, pilot()),
    ]:
        with open(os.path.join(fx, name), "w") as f:
            f.write(HEAD.format(what=what, seed=seed) + "\n".join(lines) + "\n")


if __name__ == "__main__":
    main()
