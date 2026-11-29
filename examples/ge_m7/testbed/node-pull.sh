#!/bin/zsh
W=${0:A:h}; start=$(date +%s); n=0
while read img; do
  [ -z "$img" ] && continue
  ref=$img; [[ $ref != */* ]] && ref=library/$ref; ref=docker.io/$ref
  for try in 1 2 3; do
    if docker exec m7p5-control-plane ctr -n k8s.io images pull --platform linux/amd64 $ref > $W/node-pull.err 2>&1; then n=$((n+1)); echo "ok $n $ref"; break; fi
    echo "fail $try $ref: $(tail -c 300 $W/node-pull.err)"
    grep -qi 'toomanyrequests\|rate limit' $W/node-pull.err && { echo RATE LIMITED; exit 2; }
    sleep 15
  done
done < $W/images.txt
echo "pulled $n in $(( $(date +%s)-start )) s"
docker exec m7p5-control-plane crictl images | grep -cE 'codewisdom|radondb|nacos|busybox'
