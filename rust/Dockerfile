FROM rust:1-slim AS build
WORKDIR /src
COPY . .
RUN cargo build --release -p sentinel-server

FROM debian:bookworm-slim
COPY --from=build /src/target/release/sentinel-server /usr/local/bin/sentinel-server
ENV SENTINEL_ADDR=0.0.0.0:8080
EXPOSE 8080
CMD ["sentinel-server"]
