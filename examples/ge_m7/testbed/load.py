"""M7-P5a's load (RFC SMYSL-10 A10-6): Train-Ticket's own scenarios (train-ticket-auto-query),
N users for D seconds against the NodePort (its queries patched: v1.0.0 reads
`startPlace`, not `startingPlace`),, every request logged with its status and latency."""
import sys, time, random, threading, csv, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import requests
from ttq.queries import Query
from ttq import scenarios
import datetime, ttq.queries
# The services run in Asia/Shanghai time; a date that is past there has no trips.
ttq.queries.datestr = (datetime.datetime.now(datetime.timezone.utc) + datetime.timedelta(hours=8)).strftime('%Y-%m-%d')
URL, USERS, SECS, OUT = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4]
lock = threading.Lock(); f = open(OUT, 'w', newline=''); w = csv.writer(f)
w.writerow(['t', 'user', 'method', 'path', 'status', 'ms'])
def logged(sess, user):
    orig = sess.request
    def req(method, url, *a, **k):
        t0 = time.time(); st = 'ERR'
        try:
            r = orig(method, url, *a, timeout=k.pop('timeout', 30), **k); st = r.status_code; return r
        finally:
            with lock: w.writerow(['%.3f' % t0, user, method, url.split('?')[0].replace(URL, ''), st, '%.1f' % ((time.time() - t0) * 1000)])
    sess.request = req
SC = [scenarios.query_and_preserve, scenarios.query_and_pay, scenarios.query_and_collect, scenarios.query_and_execute,
      scenarios.query_and_cancel, scenarios.query_and_consign, scenarios.query_and_rebook]
def user(i, end):
    rnd = random.Random(20261128 + i); random.seed(20261128 + i)
    while time.time() < end:
        q = Query(URL); logged(q.session, i)
        try:
            if not q.login(): time.sleep(5); continue
            n0 = time.time()
            while time.time() < end and time.time() - n0 < 600:  # re-login every 10 min
                try: rnd.choice(SC)(q)
                except Exception as e: pass
                time.sleep(rnd.uniform(0.5, 2.0))
        except Exception: time.sleep(5)
end = time.time() + SECS
ts = [threading.Thread(target=user, args=(i, end), daemon=True) for i in range(USERS)]
for t in ts: t.start(); time.sleep(1)
last = 0
while any(t.is_alive() for t in ts):
    time.sleep(30)
    with lock: f.flush()
f.close()
