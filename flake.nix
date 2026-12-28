{
  outputs =
    { self, ... }@args:
    let
      inputs = (import ./.tack) { overrides = args.tackOverrides or { }; };
      systems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      perSystem =
        system:
        let
          pkgs = import inputs.nixpkgs {
            inherit system;
            overlays = [ (import inputs.rust-overlay) ];
          };
          muslTarget = "${pkgs.stdenv.hostPlatform.parsed.cpu.name}-unknown-linux-musl";
          toolchain = (pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml).override {
            targets = [ muslTarget ];
          };
          craneLib = (inputs.crane.mkLib pkgs).overrideToolchain toolchain;

          commonArgs = {
            src = craneLib.cleanCargoSource ./.;
            strictDeps = true;
            CARGO_BUILD_TARGET = muslTarget;
            CARGO_BUILD_RUSTFLAGS = "-C target-feature=+crt-static";
            nativeBuildInputs = [ pkgs.pkgsStatic.stdenv.cc ];
          };

          pkg = craneLib.buildPackage (
            commonArgs
            // {
              cargoArtifacts = craneLib.buildDepsOnly commonArgs;
            }
          );
        in
        {
          packages.${system}.default = pkg;
          devShells.${system}.default = craneLib.devShell {
            inputsFrom = [ pkg ];
            inherit (commonArgs) CARGO_BUILD_TARGET CARGO_BUILD_RUSTFLAGS;

            packages = with pkgs; [
              cargo-edit
              cargo-audit
            ];
          };
        };
    in
    builtins.foldl' inputs.nixpkgs.lib.recursiveUpdate { } (map perSystem systems);
}
