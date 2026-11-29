#!/bin/zsh
# M7-P5a's hour (A10-6): 5 users of Train-Ticket's scenarios for 3600 s, memory every 30 s,
# per-container CPU and memory at the start and the end, pod restarts before and after.
W=${0:A:h}; O=$W/hour; mkdir -p $O; export KUBECONFIG=$W/kubeconfig
snap() { docker exec m7p5-control-plane crictl stats -o json > $O/stats-$1.json; kubectl -n tt get pods -o json > $O/pods-$1.json; }
date +%s > $O/start; snap start
rm -f $O/done; zsh $W/sample.sh 3700 $O/done $O/memory.csv &
cd $W && $W/venv/bin/python load.py http://localhost:32677 5 3600 $O/requests.csv > $O/load.log 2>&1
touch $O/done; wait
snap end; date +%s > $O/end
echo "hour done $(date)"
