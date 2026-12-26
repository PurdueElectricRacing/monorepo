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
        tvCompiler = pkgs.pkgsCross.aarch64-multiplatform.stdenv.cc;
      in {
        devShells.tv = pkgs.mkShell {
          packages = [ pkgs.cmake pkgs.python3 ]
            ++ pkgs.lib.optional pkgs.stdenv.hostPlatform.isLinux tvCompiler;
          shellHook = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isLinux ''
            export TV_CXX="${tvCompiler}/bin/${tvCompiler.targetPrefix}g++"
          '';
        };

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
            openocd
            stlink-tool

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
            echo "  OpenOCD:    $(openocd --version 2>&1 | head -n1)"
            echo "  Python:     $(python --version)"
            echo "  Rust:       $(rustc --version)"
            echo "  WASM:       $(wasm-bindgen --version)"
          '';
        };
      });
}
