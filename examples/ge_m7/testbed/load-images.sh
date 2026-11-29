#!/bin/zsh
# The rebuilt images (rebase.sh) into the kind node, through an archive: `kind load docker-image`
# fails on images whose platforms are only partly present.
W=${0:A:h}
docker save -o $W/m7p5-images.tar $(docker images --format '{{.Repository}}:{{.Tag}}' | grep '^m7p5/')
kind load image-archive $W/m7p5-images.tar --name m7p5
docker exec m7p5-control-plane crictl images | grep -c 'm7p5/'
