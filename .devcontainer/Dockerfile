FROM rust:1-bookworm

# markdown-link-check (npm) and codespell (pip) for `make lint-docs`, plus
# build-essential/pkg-config/libssl-dev for native crates in the workspace.
RUN apt-get update && apt-get install -y --no-install-recommends \
      build-essential \
      pkg-config \
      libssl-dev \
      libdbus-1-3 \
      git \
      curl \
      nodejs \
      npm \
      python3 \
      python3-pip \
    && rm -rf /var/lib/apt/lists/*

RUN pip install --no-cache-dir --break-system-packages codespell==2.4.1

# rust-toolchain.toml pins channel/targets/components and rustup applies it
# automatically on first cargo/rustup invocation inside the repo; installed
# here too so the first `make check` doesn't pay that download on top of it.
RUN rustup target add wasm32v1-none \
    && rustup component add rustfmt clippy

# Same install method CI's `examples` job uses. Note: that job's --version
# 22.0.1 flag no longer exists in the installer on stellar/stellar-cli's main
# branch (it now only supports --user/--dir=/--install-deps/--help and always
# installs the latest release) -- CI's own call is stale and would fail the
# same way if re-run; flagged separately, out of scope for this issue.
#
# PATH is exported for this RUN step too: the installer's own post-install
# check looks for `stellar` on PATH before the ENV below ever takes effect.
ENV PATH="/root/.local/bin:${PATH}"
RUN curl -fsSL https://github.com/stellar/stellar-cli/raw/main/install.sh | bash -s -- --user
