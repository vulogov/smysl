#!/bin/zsh
# M7-P5a: remove every Train-Ticket release, pod and volume from the tt namespace.
W=${0:A:h}; export KUBECONFIG=$W/kubeconfig
for r in $(helm list -n tt -q); do helm uninstall $r -n tt > /dev/null; done
kubectl -n tt delete deploy,svc,secret,cm --all > /dev/null 2>&1
kubectl -n tt delete pod --all --grace-period=0 --force > /dev/null 2>&1
kubectl -n tt delete pvc --all --wait=false > /dev/null
docker exec m7p5-control-plane sh -c 'for p in $(crictl pods -q --namespace tt); do crictl stopp $p >/dev/null; crictl rmp $p >/dev/null; done'
kubectl -n tt wait --for=delete pvc --all --timeout=120s > /dev/null 2>&1
kubectl -n tt get all,pvc --no-headers 2>/dev/null | wc -l
