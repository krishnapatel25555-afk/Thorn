# Build only on a disposable Linux box, using the minimal exported context described in README.
ARG RUST_BASE
ARG NODE_BASE
ARG PYTHON_BASE
FROM ${PYTHON_BASE} AS py
FROM ${NODE_BASE} AS node
FROM ${RUST_BASE} AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY compiler/ compiler/
RUN cargo build --offline --release --locked
FROM ${RUST_BASE}
COPY --from=py /usr/local/ /usr/local/
COPY --from=build /src/target/release/thorn /usr/local/bin/thorn
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY REVISION /opt/THORN_REVISION
COPY child.py /opt/check-one.py
WORKDIR /work
USER 65534:65534
ENTRYPOINT ["python3","-I","/opt/check-one.py"]
