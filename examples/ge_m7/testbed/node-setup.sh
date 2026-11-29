#!/bin/zsh
# M7-P5a: the kind node's containerd runs with LimitNOFILE=infinity, so every container gets an
# open-files limit of 2^30, and MySQL 5.7 allocates against it until the OOM killer stops it.
docker exec m7p5-control-plane sh -c 'mkdir -p /etc/systemd/system/containerd.service.d &&
  printf "[Service]\nLimitNOFILE=1048576\n" > /etc/systemd/system/containerd.service.d/nofile.conf &&
  systemctl daemon-reload && systemctl restart containerd'
