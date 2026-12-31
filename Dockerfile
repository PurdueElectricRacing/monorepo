FROM ubuntu:26.04

# prevent apt packages from prompting interactively during the build
ENV DEBIAN_FRONTEND=noninteractive

# install deps
RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential \
    bzip2 \
    ca-certificates \
    chrpath \
    clang \
    clang-format \
    cmake \
    cpio \
    cppcheck \
    curl \
    debianutils \
    diffstat \
    file \
    g++ \
    g++-aarch64-linux-gnu \
    gawk \
    gcc \
    gcc-arm-none-eabi \
    git \
    lcov \
    libacl1 \
    libclang-rt-dev \
    libcrypt-dev \
    libgtest-dev \
    libnewlib-arm-none-eabi \
    libssl-dev \
    libudev-dev \
    libxcb-render0-dev \
    libxcb-shape0-dev \
    libxcb-xfixes0-dev \
    libxkbcommon-dev \
    llvm \
    locales \
    make \
    ninja-build \
    pkg-config \
    python3 \
    python3-git \
    python3-jinja2 \
    python3-pexpect \
    python3-venv \
    socat \
    texinfo \
    unzip \
    wget \
    xz-utils \
    zstd \
    && echo 'en_US.UTF-8 UTF-8' >> /etc/locale.gen \
    && locale-gen \
    && rm -rf /var/lib/apt/lists/*

# setup python environment

ENV VIRTUAL_ENV=/opt/venv
RUN python3 -m venv $VIRTUAL_ENV
ENV PATH="$VIRTUAL_ENV/bin:$PATH"

COPY ./requirements.txt /usr/requirements.txt
RUN python3 -m pip install --requirement /usr/requirements.txt

# setup Rust environment
ENV RUSTUP_HOME=/opt/rustup
ENV CARGO_HOME=/opt/cargo
ENV PATH="$CARGO_HOME/bin:$PATH"

RUN curl --proto '=https' --tlsv1.2 --fail --silent --show-error \
        https://sh.rustup.rs \
        --output /tmp/rustup-init.sh \
    && sh /tmp/rustup-init.sh \
        -y \
        --no-modify-path \
        --profile minimal \
        --default-toolchain stable \
    && rustup component add clippy rustfmt \
    && rustup target add wasm32-unknown-unknown \
    && rm /tmp/rustup-init.sh

# install diesel CLI
RUN cargo install diesel_cli --version 2.3.3 --locked \
    --no-default-features --features sqlite-bundled

# install wasm-bindgen CLI (version must match wasm-bindgen in daq/Cargo.lock)
RUN cargo install wasm-bindgen-cli --version 0.2.128 --locked
