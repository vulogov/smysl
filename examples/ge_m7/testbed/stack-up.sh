#!/bin/zsh
# Clean namespace, the capture stack, Train-Ticket with tracing, then Ready, idle memory and a trial.
W=${0:A:h}; cd $W; export KUBECONFIG=$W/kubeconfig
echo "reset left $(zsh tt-reset.sh 2>/dev/null)"
for img in jaegertracing/all-in-one:1.62.0 prom/prometheus:v2.55.1; do
  docker exec m7p5-control-plane ctr -n k8s.io images pull docker.io/$img > /dev/null && echo "pulled $img"; done
docker exec m7p5-control-plane ctr -n k8s.io images pull ghcr.io/open-telemetry/opentelemetry-operator/autoinstrumentation-java:2.10.0 > /dev/null && echo "pulled otel agent"
kubectl delete namespace obs --ignore-not-found > /dev/null; kubectl apply -f obs.yaml > /dev/null
kubectl -n obs rollout status deploy/jaeger --timeout=5m && kubectl -n obs rollout status deploy/prometheus --timeout=5m
TRACING=1 bash tt-deploy.sh > deploy.log 2>&1; echo "deploy exit $?"; grep -E "replicas|tracing agent" deploy.log
s=$(date +%s)
for d in $(grep -v '^ts-ui-dashboard$' rebased.txt); do kubectl -n tt rollout status deploy/$d --timeout=25m > /dev/null || echo "rollout stuck $d"; done
while [ $(( $(date +%s)-s )) -lt 1500 ]; do nr=$(kubectl -n tt get pods --no-headers | awk '{split($2,a,"/"); if(a[1]!=a[2] || $3!="Running") n++} END{print n+0}'); [ "$nr" = 0 ] && break; sleep 10; done
echo "ready wait $(( $(date +%s)-s )) s"
kubectl -n tt get pods --no-headers | awk '{print $2,$3,$4}' | sort | uniq -c
sleep 60; docker exec m7p5-control-plane free -m | awk '/Mem/{print "available MiB idle",$7}'
$W/venv/bin/python load.py http://localhost:32677 2 60 $W/trial.csv > trial.log 2>&1
awk -F, 'NR>1{print $5}' trial.csv | sort | uniq -c
kubectl -n obs port-forward svc/jaeger 16686:16686 > /dev/null 2>&1 & pf=$!; sleep 3
curl -s localhost:16686/api/services | python3 -c 'import json,sys; d=json.load(sys.stdin)["data"] or []; print("jaeger services",len(d))'
kill $pf
kubectl -n obs port-forward svc/prometheus 9090:9090 > /dev/null 2>&1 & pf=$!; sleep 3
curl -s 'localhost:9090/api/v1/query?query=count(container_memory_working_set_bytes)' | python3 -c 'import json,sys; print("prometheus series", json.load(sys.stdin)["data"]["result"])'
kill $pf
