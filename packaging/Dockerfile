# Synapse Lab Console container image. Build from the repository root:
#   docker build -f packaging/Dockerfile -t synapse-lab-console:<version> .
#
# Data and the master key are separate volumes on purpose: back them up to different places.
#   docker run --rm -v synapse-lab-data:/var/lib/synapse-lab-console -v synapse-lab-keys:/etc/synapse-lab-console/keys synapse-lab-console init
#   docker run --rm -i -v ... synapse-lab-console bootstrap-admin <loginId> "<name>" -   < password.txt
#   docker run -d -p 127.0.0.1:8080:8080 -v ... synapse-lab-console

FROM node:22-bookworm-slim AS console
WORKDIR /src/console
COPY console/package.json console/package-lock.json ./
RUN npm ci
COPY console/ ./
RUN npm run build && npm run check:csp

FROM rust:1-bookworm AS server
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY server server
COPY tests tests
COPY --from=console /src/console/dist console/dist
RUN cargo build --release --locked -p synapse-lab-api --bin synapse-lab-console \
 && grep -aq 'id="root"' target/release/synapse-lab-console

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /var/lib/synapse-lab-console --shell /usr/sbin/nologin synapse-lab \
 && install -d -m 0750 -o synapse-lab -g synapse-lab /var/lib/synapse-lab-console /var/lib/synapse-lab-console/blobs \
 && install -d -m 0700 -o synapse-lab -g synapse-lab /etc/synapse-lab-console/keys
COPY --from=server /src/target/release/synapse-lab-console /usr/local/bin/synapse-lab-console

ENV SYNAPSE_LAB_DATABASE_URL=sqlite:///var/lib/synapse-lab-console/synapse-lab-console.sqlite \
    SYNAPSE_LAB_BLOB_DIR=/var/lib/synapse-lab-console/blobs \
    SYNAPSE_LAB_MASTER_KEY_FILE=/etc/synapse-lab-console/keys/master.key \
    SYNAPSE_LAB_BIND=0.0.0.0:8080 \
    RUST_LOG=info
VOLUME ["/var/lib/synapse-lab-console", "/etc/synapse-lab-console/keys"]
USER synapse-lab
EXPOSE 8080
# Orchestrators should probe GET /healthz (liveness) and GET /readyz (readiness).
ENTRYPOINT ["/usr/local/bin/synapse-lab-console"]
