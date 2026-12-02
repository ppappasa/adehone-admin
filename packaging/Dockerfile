# adehone-admin container image. Build from the repository root:
#   docker build -f packaging/Dockerfile -t adehone-admin:<version> .
#
# Data and the master key are separate volumes on purpose: back them up to different places.
#   docker run --rm -v adehone-data:/var/lib/adehone-admin -v adehone-keys:/etc/adehone-admin/keys adehone-admin init
#   docker run --rm -i -v ... adehone-admin bootstrap-admin <loginId> "<name>" -   < password.txt
#   docker run -d -p 127.0.0.1:8080:8080 -v ... adehone-admin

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
RUN cargo build --release --locked -p adehone-api --bin adehone-admin \
 && grep -aq 'id="root"' target/release/adehone-admin

FROM debian:bookworm-slim
RUN useradd --system --uid 10001 --home-dir /var/lib/adehone-admin --shell /usr/sbin/nologin adehone \
 && install -d -m 0750 -o adehone -g adehone /var/lib/adehone-admin /var/lib/adehone-admin/blobs \
 && install -d -m 0700 -o adehone -g adehone /etc/adehone-admin/keys
COPY --from=server /src/target/release/adehone-admin /usr/local/bin/adehone-admin

ENV ADEHONE_DATABASE_URL=sqlite:///var/lib/adehone-admin/adehone-admin.sqlite \
    ADEHONE_BLOB_DIR=/var/lib/adehone-admin/blobs \
    ADEHONE_MASTER_KEY_FILE=/etc/adehone-admin/keys/master.key \
    ADEHONE_BIND=0.0.0.0:8080 \
    RUST_LOG=info
VOLUME ["/var/lib/adehone-admin", "/etc/adehone-admin/keys"]
USER adehone
EXPOSE 8080
# Orchestrators should probe GET /healthz (liveness) and GET /readyz (readiness).
ENTRYPOINT ["/usr/local/bin/adehone-admin"]
