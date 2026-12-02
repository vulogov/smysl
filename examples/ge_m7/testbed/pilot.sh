#!/bin/zsh
# M7-P5b's pilot (RFC SMYSL-10 A10-13): fixtures/ge_m7/testbed-pilot.txt's 6 cases, one after another.
W=${0:A:h}; cd $W
P=${1:?the path to fixtures/ge_m7/testbed-pilot.txt}
mkdir -p $W/pilot
for i in 0 1 2 3 4 5; do $W/venv/bin/python case.py $P $i $W/pilot 2>&1 | tee $W/pilot/case$i.log; done
echo "pilot done $(date)"
