{
  description = "Dev shell for PurdueElectricRacing/monorepo";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-25.11";
    rust-overlay.url = "github:oxalica/rust-overlay";
    flake-utils.url = "github:numtide/flake-utils";
  };

  outputs = { self, nixpkgs, rust-overlay, flake-utils }:
    flake-utils.lib.eachDefaultSystem (system:
      let
        overlays = [ (import rust-overlay) ];

        pkgs = import nixpkgs {
          inherit system overlays;
        };

        python = pkgs.python312.withPackages (ps: with ps; [
          pip
          jinja2
          pydantic
          pytest
          matplotlib
          numpy
          requests
          polars
          pandas
        ]);

        runtimeLibs = with pkgs; [
          glib
          libGL
          xorg.libX11
          fontconfig
          freetype
          wayland
          libxkbcommon
          mesa
          dbus
        ];

        # Pin wasm-bindgen-cli to match wasm-bindgen in daq/Cargo.lock.
        wasmBindgenCli = pkgs.buildWasmBindgenCli rec {
          src = pkgs.fetchCrate {
            pname = "wasm-bindgen-cli";
            version = "0.2.128";
            hash = "sha256-a7lcXJnnZkYReja+iUO7NqqrWyv3toxnUgQb8s4IS5s=";
          };

          cargoDeps = pkgs.rustPlatform.fetchCargoVendor {
            inherit src;
            inherit (src) pname version;
            hash = "sha256-R1Tas33Ursy8kqsxguAkG0ZhNed2n5uFTAhw1l2qlLY=";
          };
        };
        # Cross-compiler for torque_vectoring (aarch64 Linux, static linking).
        aarch64Gcc = let
          aarch64 = pkgs.pkgsCross.aarch64-multiplatform;
        in aarch64.buildPackages.gcc.override {
          extraBuildCommands = ''
            echo "-L${aarch64.glibc.static}/lib" >> $out/nix-support/cc-ldflags
          '';
        };
      in {
        devShells.default = pkgs.mkShell {
          packages = with pkgs; [
            cmake
            gnumake
            ninja

            gcc
            clang
            libclang
            clang-tools
            llvmPackages.llvm
            lcov
            gtest
            cppcheck

            gcc-arm-embedded
            aarch64Gcc
            openocd
            stlink-tool
            openssh

            (rust-bin.stable.latest.default.override {
              extensions = [
                "rust-src"
                "clippy"
                "rustfmt"
                "rust-analyzer"
              ];
              targets = [
                "wasm32-unknown-unknown"
              ];
            })
            wasmBindgenCli

            (diesel-cli.override {
              sqliteSupport = true;
              postgresqlSupport = false;
              mysqlSupport = false;
            })
            sqlite

            python
            mypy

            pkg-config
            systemd
            udev
            wayland
            wayland-protocols
            libxkbcommon
            mesa
            libGL
            dbus

            direnv
            nix-direnv
          ];

          shellHook = ''
            export LD_LIBRARY_PATH="${pkgs.lib.makeLibraryPath runtimeLibs}:$LD_LIBRARY_PATH"

            export CC="${pkgs.gcc}/bin/gcc"
            export CXX="${pkgs.gcc}/bin/g++"
            export PGO_CXX="${pkgs.llvmPackages.clang}/bin/clang++"
            export LLVM_PROFDATA="${pkgs.llvmPackages.llvm}/bin/llvm-profdata"

            echo "Purdue Electric Racing development environment"
            echo "  CMake:      $(cmake --version | head -n1)"
            echo "  Ninja:      $(ninja --version)"
            echo "  GCC:        $($CC --version | head -n1)"
            echo "  G++:        $($CXX --version | head -n1)"
            echo "  ARM GCC:    $(arm-none-eabi-gcc --version | head -n1)"
            echo "  AArch64:    $(aarch64-unknown-linux-gnu-g++ --version | head -n1)"
            echo "  OpenOCD:    $(openocd --version 2>&1 | head -n1)"
            echo "  Python:     $(python --version)"
            echo "  Rust:       $(rustc --version)"
            echo "  WASM:       $(wasm-bindgen --version)"
          '';
        };
      });
}
