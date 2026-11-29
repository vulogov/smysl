#!/bin/zsh
W=${0:A:h}
start=$(date +%s)
n=0
while read img; do
  [ -z "$img" ] && continue
  for try in 1 2 3; do
    if docker pull -q --platform linux/amd64 $img > /dev/null 2> $W/pull.err; then n=$((n+1)); echo "ok $n $img"; break; fi
    echo "fail $try $img: $(head -c 300 $W/pull.err)"
    grep -qi 'rate limit\|toomanyrequests' $W/pull.err && { echo "RATE LIMITED"; exit 2; }
    sleep 20
  done
done < $W/host-images.txt
echo "pulled $n in $(( $(date +%s) - start )) s"
docker system df | head -2
