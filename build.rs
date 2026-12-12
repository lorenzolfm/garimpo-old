const PROTO_ROOT: &str = "proto";

const GARIMPO_V1: [&str; 4] = [
    "proto/garimpo/v1/garimpo.proto",
    "proto/garimpo/v1/projects.proto",
    "proto/garimpo/v1/slots.proto",
    "proto/garimpo/v1/runs.proto",
];

const ADMIN_V1: [&str; 1] = ["proto/garimpo/admin/v1/admin.proto"];

const PACKAGES: [(&[&str], bool); 2] = [(&GARIMPO_V1, true), (&ADMIN_V1, false)];

fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("cargo::rerun-if-changed={PROTO_ROOT}");
    for &(files, debug) in &PACKAGES {
        let configured = tonic_prost_build::configure().build_server(false);
        let configured = if debug { configured } else { configured.skip_debug(["."]) };
        configured.compile_protos(files, &[PROTO_ROOT])?;
    }
    Ok(())
}
