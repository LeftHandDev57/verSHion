//! The RDKit bridge for the molecular-structure figure: turns a molecule source into the saved
//! drawing paths that `vershion_figures::figures::science` renders. It spawns a local Python, so it
//! stays in the app (desktop and the authoring CLI) and out of the figures core and its wasm build.

/// Only called from an explicit desktop action or the local authoring CLI.
pub fn prepare_molecule(source: &str) -> Result<String, String> {
    use std::{
        io::Write,
        process::{Command, Stdio},
    };
    if source.len() > 65536 {
        return Err("Use one molecule below 64 KiB.".into());
    }
    let python = std::env::var_os("VERSHION_SCIENCE_PYTHON").unwrap_or_else(|| "python3".into());
    let mut child = Command::new(python)
        .args([
            "-I",
            "-c",
            include_str!("../tools/science/molecule.py"),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|_| "Set VERSHION_SCIENCE_PYTHON to a Python with RDKit.")?;
    let sent = child.stdin.take().unwrap().write_all(source.as_bytes());
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        let msg = String::from_utf8_lossy(&output.stderr);
        return Err(if msg.contains("ModuleNotFoundError") {
            "Install RDKit and set VERSHION_SCIENCE_PYTHON.".into()
        } else {
            "RDKit could not read this molecule. Check the structure and valences.".into()
        });
    }
    sent.map_err(|e| e.to_string())?;
    String::from_utf8(output.stdout).map_err(|e| e.to_string())
}
