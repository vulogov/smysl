#!/bin/zsh
# M7-P5a: v1.0.0's services carry no tracer of their own (their jars hold Spring's actuator and
# micrometer-core only; the release's tracing is a SkyWalking agent). Each rebased Java service gets
# the OpenTelemetry Java agent, copied in by an init container, exporting OTLP to Jaeger (obs).
# Only the instrumentations that carry requests across services, to the database and through
# RabbitMQ are on (A16-2); Hibernate's and Spring Data's internal spans are off.
W=${0:A:h}; export KUBECONFIG=$W/kubeconfig; ns=tt; n=0
AGENT=ghcr.io/open-telemetry/opentelemetry-operator/autoinstrumentation-java:2.10.0
JOPTS=$(grep '^JOPTS=' $W/tt-deploy.sh | cut -d'"' -f2)
for d in $(grep -v '^ts-ui-dashboard$' $W/rebased.txt); do
  kubectl -n $ns patch deployment $d --type=strategic -p "$(cat <<P
{"spec":{"template":{"spec":{
  "initContainers":[{"name":"otel-agent","image":"$AGENT","imagePullPolicy":"IfNotPresent",
    "command":["cp","/javaagent.jar","/otel/javaagent.jar"],"volumeMounts":[{"name":"otel","mountPath":"/otel"}]}],
  "volumes":[{"name":"otel","emptyDir":{}}],
  "containers":[{"name":"$d","volumeMounts":[{"name":"otel","mountPath":"/otel"}],"env":[
    {"name":"JAVA_TOOL_OPTIONS","value":"$JOPTS -javaagent:/otel/javaagent.jar"},
    {"name":"OTEL_SERVICE_NAME","value":"$d"},
    {"name":"OTEL_EXPORTER_OTLP_ENDPOINT","value":"http://jaeger.obs:4318"},
    {"name":"OTEL_EXPORTER_OTLP_PROTOCOL","value":"http/protobuf"},
    {"name":"OTEL_TRACES_SAMPLER","value":"always_on"},
    {"name":"OTEL_METRICS_EXPORTER","value":"none"},
    {"name":"OTEL_LOGS_EXPORTER","value":"none"},
    {"name":"OTEL_INSTRUMENTATION_COMMON_DEFAULT_ENABLED","value":"false"},
    {"name":"OTEL_INSTRUMENTATION_TOMCAT_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_SERVLET_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_SPRING_WEBMVC_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_SPRING_WEB_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_APACHE_HTTPCLIENT_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_HTTP_URL_CONNECTION_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_NETTY_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_REACTOR_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_REACTOR_NETTY_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_SPRING_WEBFLUX_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_SPRING_CLOUD_GATEWAY_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_JDBC_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_RABBITMQ_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_SPRING_RABBIT_ENABLED","value":"true"},
    {"name":"OTEL_INSTRUMENTATION_EXECUTORS_ENABLED","value":"true"}]}]}}}}
P
)" > /dev/null && n=$((n+1))
done
echo "tracing agent added to $n deployments"
