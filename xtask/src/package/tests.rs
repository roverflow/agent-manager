use std::fs;
use std::path::PathBuf;
use std::process::Command;

use serde_json::{Value, json};

use super::config::Config;
use crate::process::{output_of, root};

fn metadata() -> Vec<u8> {
    output_of(
        Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .current_dir(root().unwrap()),
    )
    .unwrap()
}

fn settings(config: &Config) -> Value {
    serde_json::from_str(&config.to_string()).unwrap()
}

fn icon(name: &str) -> Vec<u8> {
    fs::read(root().unwrap().join("packaging/icons").join(name)).unwrap()
}

fn big_endian(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

fn png_size(png: &[u8]) -> (u32, u32) {
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"), "not a PNG");
    (big_endian(&png[16..]), big_endian(&png[20..]))
}

#[test]
fn the_app_and_the_cli_have_one_version() {
    let metadata = metadata();
    let config = Config::from_metadata(&metadata).unwrap();
    let all: Value = serde_json::from_slice(&metadata).unwrap();
    let mut packages = all["packages"].as_array().unwrap().iter();
    let cli = packages.find(|p| p["name"] == "am-cli").unwrap();
    assert_eq!(cli["version"], config.version());
}

#[test]
fn every_file_the_settings_name_exists() {
    let config = settings(&Config::from_metadata(&metadata()).unwrap());
    let icons = config["icons"].as_array().unwrap().iter();
    let resources = config["resources"].as_array().unwrap().iter();
    let files: Vec<PathBuf> = icons
        .chain(resources.map(|r| &r["src"]))
        .chain([&config["nsis"]["installer-icon"]])
        .map(|file| root().unwrap().join(file.as_str().unwrap()))
        .collect();
    assert!(files.len() > 3);
    for file in files {
        assert!(file.is_file(), "{} is missing", file.display());
    }
}

#[test]
fn a_missing_or_empty_identity_signs_ad_hoc() {
    let mut config = Config::from_metadata(&metadata()).unwrap();
    for (given, used) in [
        (None, "-"),
        (Some(""), "-"),
        (Some("Developer ID"), "Developer ID"),
    ] {
        config.sign_as(given);
        let macos = &settings(&config)["macos"];
        assert_eq!(macos["signingIdentity"], json!(used));
        assert_eq!(
            macos["minimum-system-version"],
            config.oldest_macos().unwrap()
        );
    }
}

#[test]
fn png_icons_have_the_size_in_their_name() {
    for size in [32, 64, 128, 256, 512] {
        assert_eq!(png_size(&icon(&format!("{size}x{size}.png"))), (size, size));
    }
}

#[test]
fn the_windows_icon_has_the_sizes_explorer_and_the_taskbar_use() {
    let ico = icon("icon.ico");
    assert_eq!(ico[..4], [0, 0, 1, 0]);
    let mut sizes: Vec<u32> = ico[6..]
        .chunks(16)
        .take(ico[4].into())
        .map(|entry| {
            let at = u32::from_le_bytes(entry[12..16].try_into().unwrap());
            png_size(&ico[usize::try_from(at).unwrap()..]).0
        })
        .collect();
    sizes.sort_unstable();
    for size in [16, 32, 48, 256] {
        assert!(sizes.contains(&size), "no {size} px image in {sizes:?}");
    }
}

#[test]
fn the_macos_icon_has_every_size_up_to_1024() {
    let icns = icon("icon.icns");
    assert_eq!(&icns[..4], b"icns");
    assert_eq!(usize::try_from(big_endian(&icns[4..])).unwrap(), icns.len());
    let mut sizes = Vec::new();
    let mut rest = &icns[8..];
    while !rest.is_empty() {
        let (image, next) = rest.split_at(big_endian(&rest[4..]).try_into().unwrap());
        if image[8..].starts_with(b"\x89PNG") {
            sizes.push(png_size(&image[8..]).0);
        }
        rest = next;
    }
    for size in [128, 256, 512, 1024] {
        assert!(sizes.contains(&size), "no {size} px image in {sizes:?}");
    }
}
