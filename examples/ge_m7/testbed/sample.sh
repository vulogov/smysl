#!/bin/zsh
# Node memory and CPU every 30 s, until the file named by $2 exists or $1 seconds pass.
W=${0:A:h}; end=$(( $(date +%s) + $1 ))
echo "t,node_mem,node_cpu,vm_free_mib" > $3
while [ $(date +%s) -lt $end ] && [ ! -e $2 ]; do
  s=$(docker stats --no-stream --format '{{.MemUsage}},{{.CPUPerc}}' m7p5-control-plane | sed 's| / [^,]*||')
  free=$(docker exec m7p5-control-plane free -m | awk "/^Mem:/{print \$7}")
  echo "$(date +%s),$s,$free" >> $3
  sleep 30
done
