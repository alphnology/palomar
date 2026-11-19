# Build both UI and server with the versions pinned by this repository.
FROM node:24.22.1-bookworm-slim AS ui
WORKDIR /app
COPY ui/package.json ui/package-lock.json ./ui/
RUN npm ci --prefix ui --no-audit --no-fund
COPY ui ./ui
COPY assets ./assets
# UI type checks include tests that import shared wire fixtures.
COPY tests/fixtures ./tests/fixtures
RUN npm run build --prefix ui

FROM rust:1.94-bookworm AS server
WORKDIR /app
COPY Cargo.toml Cargo.lock rust-toolchain.toml build.rs ./
COPY crates ./crates
COPY src ./src
COPY --from=ui /app/ui/dist ./ui/dist
RUN cargo build --release --features embed-ui --locked

FROM gcr.io/distroless/cc-debian12:nonroot
COPY --from=server /app/target/release/palomar /usr/local/bin/palomar
ENV PALOMAR_HOST=0.0.0.0 PALOMAR_PORT=4590
EXPOSE 4590
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/palomar"]
