FROM node:26-trixie-slim AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

FROM rust:1.100-slim-trixie AS app
WORKDIR /app
# Build the dependencies on their own first, so that a source change does not rebuild them.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && touch src/lib.rs \
    && cargo build --release --locked && rm -r src
COPY src ./src
COPY benchmark ./benchmark
RUN touch src/main.rs src/lib.rs && cargo build --release --locked && mkdir /data

FROM gcr.io/distroless/cc-debian13:nonroot
COPY --from=app /app/target/release/nordic-fin-bench /usr/local/bin/nordic-fin-bench
COPY --from=web /web/dist /web
COPY --from=app --chown=nonroot:nonroot /data /data
COPY --chown=nonroot:nonroot releases /releases
ENV NORDIC_FIN_BENCH_DATA=/data NORDIC_FIN_BENCH_RELEASE=/releases/2026.1
ENV NORDIC_FIN_BENCH_WEB=/web NORDIC_FIN_BENCH_LISTEN=0.0.0.0:8080
VOLUME /data
EXPOSE 8080
ENTRYPOINT ["nordic-fin-bench"]
CMD ["serve"]
