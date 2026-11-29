FROM --platform=linux/amd64 nacos/nacos-server:2.0.1 AS src
FROM eclipse-temurin:8-jre
COPY --from=src /home/nacos /home/nacos
COPY --from=src /usr/share/zoneinfo/Asia/Shanghai /etc/localtime
RUN echo 'Asia/Shanghai' > /etc/timezone
ENV MODE=cluster PREFER_HOST_MODE=ip BASE_DIR=/home/nacos CLASSPATH=.:/home/nacos/conf: \
    CLUSTER_CONF=/home/nacos/conf/cluster.conf FUNCTION_MODE=all NACOS_USER=nacos \
    JAVA=/opt/java/openjdk/bin/java JVM_XMS=1g JVM_XMX=1g JVM_XMN=512m JVM_MS=128m JVM_MMS=320m \
    NACOS_DEBUG=n TOMCAT_ACCESSLOG_ENABLED=false TIME_ZONE=Asia/Shanghai
WORKDIR /home/nacos
EXPOSE 8848
ENTRYPOINT ["bin/docker-startup.sh"]
