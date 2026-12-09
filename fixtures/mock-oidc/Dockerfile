FROM eclipse-temurin:21-jre-alpine
COPY --from=ghcr.io/navikt/mock-oauth2-server:2.1.10 /app /app
COPY config.json /app/config.json
WORKDIR /app
EXPOSE 8080
ENTRYPOINT ["java", "-cp", "@/app/jib-classpath-file", "no.nav.security.mock.oauth2.StandaloneMockOAuth2ServerKt"]
