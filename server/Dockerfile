# The tlumach-server image, built with the repository root as the context.

FROM docker.io/library/rust:1.100-slim-trixie AS build
COPY sync /src/sync
COPY server /src/server
WORKDIR /src/server
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/server/target \
    cargo build --release --locked \
  && cp target/release/tlumach-server /usr/local/bin/

# The same base as the web's backup.sh, so the server already has its layers
FROM docker.io/library/debian:trixie-slim
COPY --from=build /usr/local/bin/tlumach-server /usr/local/bin/
# A new volume takes this owner and mode on its first mount
RUN mkdir -m 700 /data && chown nobody:nogroup /data
USER nobody
ENV TLUMACH_DATA=/data
ENTRYPOINT ["tlumach-server"]
