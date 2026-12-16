# Builds one Kairo Cloud service. Usage:
#   docker build -f infra/docker/service.Dockerfile --build-arg SERVICE=kairo-api -t kairo-api .
ARG RUST_VERSION=1
FROM rust:${RUST_VERSION}-slim-bookworm AS build
ARG SERVICE
WORKDIR /src
RUN apt-get update && apt-get install -y --no-install-recommends pkg-config libssl-dev libdbus-1-dev && rm -rf /var/lib/apt/lists/*
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release -p ${SERVICE} && cp target/release/${SERVICE} /service

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=build /service /service
USER nonroot
ENTRYPOINT ["/service"]
