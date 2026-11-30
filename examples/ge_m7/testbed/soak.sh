#!/bin/zsh
# M7-P5a's soak (A13-6, A14, A15): hour.sh's load and sampling for $1 seconds (default 4 h),
# with every container's stats every 30 min so that the fall in spare memory can be placed.
# Output in soak/.
W=${0:A:h}; O=$W/soak; D=${1:-14400}; mkdir -p $O; export KUBECONFIG=$W/kubeconfig
snap() { docker exec m7p5-control-plane crictl stats -o json > $O/stats-$1.json; kubectl -n tt get pods -o json > $O/pods-$1.json; }
date +%s > $O/start; snap start
rm -f $O/done; zsh $W/sample.sh $((D+100)) $O/done $O/memory.csv &
( i=1; while [ ! -e $O/done ]; do sleep 1800; [ -e $O/done ] || docker exec m7p5-control-plane crictl stats -o json > $O/stats-t$i.json; i=$((i+1)); done ) &
snaps=$!
cd $W && $W/venv/bin/python load.py http://localhost:32677 5 $D $O/requests.csv > $O/load.log 2>&1
touch $O/done; kill $snaps 2>/dev/null; wait
snap end; date +%s > $O/end
echo "soak done $(date)"
