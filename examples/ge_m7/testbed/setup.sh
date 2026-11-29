#!/bin/zsh
# M7-P5a's work directory: the two clones at the commits A11 used, patched, and the load
# generator's virtualenv. Usage: setup.sh <workdir>. The workdir lives outside the repository;
# the scripts here are copied into it, since they find their files beside themselves.
set -e
H=${0:A:h}; W=${1:?usage: setup.sh <workdir>}; mkdir -p $W/src; W=${W:A}
cp $H/*.sh $H/*.py $H/*.yaml $H/*.txt $H/*.Dockerfile $W/
git clone -q --depth 1 --branch v1.0.0 https://github.com/FudanSELab/train-ticket.git $W/src/train-ticket
git -C $W/src/train-ticket apply $H/patches/train-ticket-nacos.patch
git clone -q https://github.com/FudanSELab/train-ticket-auto-query.git $W/src/auto-query
git -C $W/src/auto-query checkout -q 9d5bc2d7a1e7dd6f3ef37b85d04a9fec57d322df
git -C $W/src/auto-query apply $H/patches/auto-query-startplace.patch
ln -sfn $W/src/auto-query $W/ttq
uv venv -q $W/venv && uv pip install -q --python $W/venv/bin/python requests
echo "work directory ready: $W"
