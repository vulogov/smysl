#!/bin/zsh
# M7-P5a: rebuild Train-Ticket's Java service images on Temurin 8 (arm64), keeping each image's
# environment, entrypoint, command and ports, and its Asia/Shanghai time zone. Images whose
# entrypoint or command does not run java (Node, Python, Go) keep their originals. The
# dashboard's OpenResty is rebuilt on an arm64 OpenResty, since LuaJIT does not start under
# Rosetta, and Nacos is rebuilt the same way. Writes rebased.txt: the deployments that use an m7p5/ image.
W=${0:A:h}; n=0; start=$(date +%s); mkdir -p $W/rebase; : > $W/rebased.txt
for img in $(grep '^codewisdom/ts-' $W/images.txt); do
  name=${${img#codewisdom/}%%:*}
  ep=$(docker image inspect $img --format '{{json .Config.Entrypoint}}')
  cmd=$(docker image inspect $img --format '{{json .Config.Cmd}}')
  ports=$(docker image inspect $img --format '{{range $p,$v := .Config.ExposedPorts}}{{$p}} {{end}}')
  envs=$(docker image inspect $img --format '{{range .Config.Env}}{{println .}}{{end}}' | grep -vE '^(PATH|JAVA_HOME|JAVA_VERSION|JAVA_DEBIAN_VERSION|CA_CERTIFICATES_JAVA_VERSION|LANG)=' | grep -v '^$' | sed 's/^/ENV /')
  df=$W/rebase/Dockerfile.$name
  if [[ $name == ts-ui-dashboard ]]; then
    { echo "FROM --platform=linux/amd64 $img AS src"; echo "FROM openresty/openresty:1.21.4.1-0-jammy"
      echo "COPY --from=src /usr/share/nginx/html /usr/share/nginx/html"
      echo "COPY --from=src /usr/local/openresty/nginx/conf/nginx.conf /usr/local/openresty/nginx/conf/nginx.conf"
      echo "COPY --from=src /etc/nginx/conf.d/default.conf /etc/nginx/conf.d/default.conf"
      echo "COPY --from=src /usr/share/zoneinfo/Asia/Shanghai /etc/localtime"
      [[ -n ${ports// /} ]] && echo "EXPOSE $ports"; [[ $cmd != null ]] && echo "CMD $cmd"; } > $df
  elif [[ "$ep $cmd" == *java* ]]; then
    { echo "FROM --platform=linux/amd64 $img AS src"; echo "FROM eclipse-temurin:8-jre"
      echo "COPY --from=src /app /app"; echo "COPY --from=src /usr/share/zoneinfo/Asia/Shanghai /etc/localtime"
      echo "RUN echo 'Asia/Shanghai' > /etc/timezone"; [[ -n $envs ]] && echo $envs
      [[ -n ${ports// /} ]] && echo "EXPOSE $ports"; [[ $ep != null ]] && echo "ENTRYPOINT $ep"; [[ $cmd != null ]] && echo "CMD $cmd"; } > $df
  else echo "keep $name: $ep $cmd"; continue; fi
  if docker build -q -t m7p5/$name:1.0.0 -f $df $W/rebase > /dev/null 2> $W/rebase/err.$name; then
    n=$((n+1)); echo $name >> $W/rebased.txt; echo "ok $n $name"
  else echo "FAIL $name: $(tail -c 300 $W/rebase/err.$name)"; fi
done
# Nacos, natively too (A12-2): its /home/nacos on Temurin 8, its startup script unchanged.
docker build -q -t m7p5/nacos-server:2.0.1 -f $W/nacos.Dockerfile $W/rebase > /dev/null && echo "ok nacos-server"
echo "built $n in $(( $(date +%s)-start )) s"
