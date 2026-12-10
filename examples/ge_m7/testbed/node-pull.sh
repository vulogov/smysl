#!/bin/zsh
# Into the node: infrastructure images native (arm64) where published, else amd64; and the four
# non-Java services, which run as stock under Rosetta.
W=${0:A:h}; start=$(date +%s)
for img in radondb/percona:5.7.34 busybox:1.32 radondb/xenon:1.1.5-helm codewisdom/mysqlclient:0.1 rabbitmq:3.8 \
  codewisdom/ts-avatar-service:0.2.0 codewisdom/ts-news-service:1.0.0 codewisdom/ts-ticket-office-service:1.0.0 codewisdom/ts-voucher-service:1.0.0; do
  ref=$img; [[ $ref != */* ]] && ref=library/$ref; ref=docker.io/$ref
  if docker exec m7p5-control-plane ctr -n k8s.io images pull $ref > /dev/null 2>$W/np.err; then echo "native $ref"
  elif docker exec m7p5-control-plane ctr -n k8s.io images pull --platform linux/amd64 $ref > /dev/null 2>$W/np.err; then echo "amd64 $ref"
  else echo "FAIL $ref $(tail -c 200 $W/np.err)"; fi
done
echo "node pulls in $(( $(date +%s)-start )) s"
