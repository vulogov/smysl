#!/bin/zsh
# M7-P5a's Chaos Mesh, for A10-7's D cases: chart 2.8.8 with chaos-values.yaml, into namespace
# chaos-mesh. The two images are pulled into the node first, as with the other images.
W=${0:A:h}; export KUBECONFIG=$W/kubeconfig; V=2.8.8
for i in chaos-mesh chaos-daemon; do
  docker exec m7p5-control-plane ctr -n k8s.io images pull ghcr.io/chaos-mesh/$i:v$V > /dev/null && echo "pulled $i"
done
helm repo add chaos-mesh https://charts.chaos-mesh.org > /dev/null 2>&1; helm repo update chaos-mesh > /dev/null
helm upgrade --install chaos-mesh chaos-mesh/chaos-mesh --version $V -n chaos-mesh --create-namespace \
  -f $W/chaos-values.yaml --wait --timeout 5m > /dev/null && echo "chaos-mesh $V installed"
kubectl -n chaos-mesh get pods --no-headers | awk '{print $1, $2, $3}'
