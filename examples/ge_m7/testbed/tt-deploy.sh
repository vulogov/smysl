#!/bin/bash
# M7-P5a: Train-Ticket v1.0.0's quick start (hack/deploy/deploy.sh), with A10's trims:
# MySQL and Nacos at 1 replica, and every Java service's heap capped by JAVA_TOOL_OPTIONS.
set -e
# The stock helpers begin with an rm that fails on a fresh tree, so -e is off while they run.
W=$(cd "$(dirname "$0")" && pwd)
export KUBECONFIG=$W/kubeconfig
ns=tt
JOPTS="-Xmx160m -XX:+UseSerialGC -XX:MaxMetaspaceSize=128m -Xss512k"
cd $W/src/train-ticket
source hack/deploy/utils.sh
kubectl create namespace $ns --dry-run=client -o yaml | kubectl apply -f -
m=deployment/kubernetes-manifests/quickstart-k8s/charts
# One replica has no peer to ACK semi-sync, and wait_no_slave=ON makes every write wait for one.
semisync_off() {
  for i in $(seq 1 60); do
    [ -n "$(kubectl -n $ns get endpoints $1-mysql-leader -o jsonpath='{.subsets[0].addresses[0].ip}' 2>/dev/null)" ] && break; sleep 5
  done
  kubectl -n $ns exec $1-mysql-0 -c mysql -- mysql -uroot -e "SET GLOBAL rpl_semi_sync_master_enabled=0; SET GLOBAL rpl_semi_sync_master_wait_no_slave=OFF;"
}
echo "== nacos db"
helm install nacosdb -f $W/mysql-values.yaml --set replicaCount=1 --set mysql.mysqlUser=nacos --set mysql.mysqlPassword='Abcd1234#' --set mysql.mysqlDatabase=nacos $m/mysql -n $ns
kubectl rollout status statefulset/nacosdb-mysql -n $ns --timeout=20m
semisync_off nacosdb
echo "== nacos"
# The chart keeps cluster mode, which is what creates its services; the server itself runs standalone.
helm install nacos --set nacos.replicaCount=1 --set nacos.image.repository=m7p5/nacos-server --set nacos.image.tag=2.0.1 --set nacos.image.pullPolicy=Never --set nacos.db.host=nacosdb-mysql-leader --set nacos.db.username=nacos --set nacos.db.name=nacos --set nacos.db.password='Abcd1234#' $m/nacos -n $ns
kubectl rollout status statefulset/nacos -n $ns --timeout=20m
echo "== rabbitmq"
helm install rabbitmq --set rabbitmq.image.repository=rabbitmq --set rabbitmq.image.tag=3.8 $m/rabbitmq -n $ns
kubectl rollout status deployment/rabbitmq -n $ns --timeout=20m
echo "== ts db"
helm install tsdb -f $W/mysql-values.yaml --set replicaCount=1 --set mysql.mysqlUser=ts --set mysql.mysqlPassword=Ts_123456 --set mysql.mysqlDatabase=ts $m/mysql -n $ns
kubectl rollout status statefulset/tsdb-mysql -n $ns --timeout=20m
semisync_off tsdb
set +e
gen_secret_for_services ts Ts_123456 ts tsdb-mysql-leader
set -e
deploy_tt_secret $ns
# ts-wait-order-service reads a secret named after itself, which v1.0.0's scripts never create;
# its packaged jar reads WAIT_ORDER_MYSQL_PASSWORD (the source tree's application.yml differs).
kubectl -n $ns create secret generic ts-wait-order-service --from-literal=WAIT_ORDER_MYSQL_HOST=tsdb-mysql-leader \
  --from-literal=WAIT_ORDER_MYSQL_PORT=3306 --from-literal=WAIT_ORDER_MYSQL_DATABASE=ts \
  --from-literal=WAIT_ORDER_MYSQL_USER=ts --from-literal=WAIT_ORDER_MYSQL_PASSWORD=Ts_123456 --dry-run=client -o yaml | kubectl apply -f -
deploy_tt_svc $ns
update_tt_dp_cm nacos rabbitmq
python3 -I - "$JOPTS" <<'P'
import sys
p='deployment/kubernetes-manifests/quickstart-k8s/yamls/deploy.yaml'; s=open(p).read()
n=s.count('          env:\n')
s=s.replace('          env:\n','          env:\n            - name: JAVA_TOOL_OPTIONS\n              value: "%s"\n            - name: MALLOC_ARENA_MAX\n              value: "2"\n'%sys.argv[1])
open(p,'w').write(s); print('heap cap added to',n,'containers')
P
# The Java services and the dashboard run on native images (rebase.sh, rebased.txt); the Node,
# Python and Go services keep their own.
python3 -I - $W/rebased.txt <<'Q'
import re,sys
names=open(sys.argv[1]).read().split()
p='deployment/kubernetes-manifests/quickstart-k8s/yamls/deploy.yaml'; s=open(p).read()
for n in names:
    s,k=re.subn(r'image: codewisdom/%s:1.0.0\n(\s+)imagePullPolicy: IfNotPresent'%re.escape(n), r'image: m7p5/%s:1.0.0\n\1imagePullPolicy: Never'%n, s)
    assert k==1,n
open(p,'w').write(s)
Q
echo "rebased images: $(grep -c 'image: m7p5/' deployment/kubernetes-manifests/quickstart-k8s/yamls/deploy.yaml)"
# With TRACING=1, every deployment is created at 0 replicas, given the tracing agent (tracing.sh),
# and only then scaled to 1: a rollout while a service seeds its tables starts two copies of it,
# and both write the seed rows (consign-price's duplicates gave the first traced trial its
# 500s, A14-2).
if [ "${TRACING:-0}" = 1 ]; then
  sed -i.bak 's/^  replicas: 1$/  replicas: 0/' deployment/kubernetes-manifests/quickstart-k8s/yamls/deploy.yaml
  echo "deployments at 0 replicas: $(grep -c '^  replicas: 0$' deployment/kubernetes-manifests/quickstart-k8s/yamls/deploy.yaml)"
fi
kubectl apply -f deployment/kubernetes-manifests/quickstart-k8s/yamls/deploy.yaml -n $ns > /dev/null
if [ "${TRACING:-0}" = 1 ]; then
  zsh $W/tracing.sh
  # In batches of 8, 45 s apart: 41 traced JVMs starting at once time out on MySQL and restart.
  i=0; for d in $(kubectl -n $ns get deploy -o name); do
    kubectl -n $ns scale $d --replicas=1 > /dev/null; i=$((i+1)); [ $((i % 8)) = 0 ] && sleep 45
  done
fi
echo "applied $(date)"
