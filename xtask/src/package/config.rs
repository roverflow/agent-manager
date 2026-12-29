//! cargo-packager's settings: `[package.metadata.packager]` plus what only a run knows.

use std::fmt;
use std::io;
use std::path::Path;

use serde_json::{Map, Value, json};

pub struct Config(Map<String, Value>);

impl Config {
    /// Takes the output of `cargo metadata`, and the version from the app's own package.
    pub fn from_metadata(metadata: &[u8]) -> io::Result<Self> {
        let mut metadata: Value = serde_json::from_slice(metadata)?;
        let package = metadata["packages"]
            .as_array_mut()
            .and_then(|all| all.iter_mut().find(|p| p["name"] == super::APP))
            .ok_or_else(|| io::Error::other("cargo metadata does not list the app"))?;
        let version = package["version"].take();
        let Value::Object(mut settings) = package["metadata"]["packager"].take() else {
            return Err(io::Error::other(
                "Cargo.toml has no [package.metadata.packager]",
            ));
        };
        settings.insert("version".into(), version);
        Ok(Self(settings))
    }

    pub fn version(&self) -> &str {
        self.0["version"].as_str().unwrap_or_default()
    }

    pub fn oldest_macos(&self) -> io::Result<&str> {
        self.0["macos"]["minimum-system-version"]
            .as_str()
            .ok_or_else(|| io::Error::other("Cargo.toml sets no minimum-system-version"))
    }

    pub fn set_job(&mut self, format: &str, bin: &Path, out: &Path, target: Option<&str>) {
        self.0.insert("formats".into(), json!([format]));
        self.0.insert("binariesDir".into(), json!(bin));
        self.0.insert("outDir".into(), json!(out));
        self.0.insert("targetTriple".into(), json!(target));
        self.0.insert("logLevel".into(), json!("info"));
    }

    /// Signs for macOS as `identity`. Without one the signature is ad hoc (`-`), which Apple
    /// silicon needs to run the app at all. A secret the repository lacks arrives as "".
    pub fn sign_as(&mut self, identity: Option<&str>) {
        let identity = identity.filter(|name| !name.is_empty()).unwrap_or("-");
        self.0["macos"]["signingIdentity"] = json!(identity);
    }
}

impl fmt::Display for Config {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let json = serde_json::to_string(&self.0).map_err(|_| fmt::Error)?;
        f.write_str(&json)
    }
}
