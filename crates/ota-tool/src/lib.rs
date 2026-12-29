//! Shared release format. The signed bytes are compact UTF-8 JSON in Fields declaration
//! order, with no signature field or trailing newline. Keys, signatures and hashes are hex.
use ed25519_dalek::{Signature, VerifyingKey};
mod index;
pub use index::Index;
pub use semver::Version;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    io::{Cursor, Read},
};
use url::Url;

pub const MAX_MANIFEST: usize = 64 * 1024;
pub const MAX_DOWNLOAD: usize = 24 * 1024 * 1024;
pub const MAX_EXPANDED: usize = 64 * 1024 * 1024;
pub const MAX_FILES: usize = 512;
pub type Files = BTreeMap<String, Vec<u8>>;
pub type Result<T> = std::result::Result<T, String>;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Fields {
    pub ui_version: Version,
    pub min_host_api: u32,
    pub schema_version: u32,
    pub notes: String,
    pub bundle_url: String,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    #[serde(flatten)]
    pub fields: Fields,
    pub signature: String,
}

pub fn https(input: &str) -> Result<Url> {
    let url = Url::parse(input).map_err(|e| e.to_string())?;
    if url.scheme() != "https" || !url.username().is_empty() || url.password().is_some() {
        return Err("Expected an HTTPS URL without credentials".into());
    }
    Ok(url)
}

pub fn digest(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}

impl Fields {
    pub fn canonical(&self) -> Result<Vec<u8>> {
        https(&self.bundle_url)?;
        if !self.ui_version.build.is_empty()
            || self.sha256.len() != 64
            || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("Invalid UI version or SHA-256".into());
        }
        serde_json::to_vec(self).map_err(|e| e.to_string())
    }

    pub fn compatible(&self, api: u32, schema: u32) -> bool {
        self.min_host_api <= api && self.schema_version == schema
    }

    /// Files never touch the filesystem individually. A verified ZIP stays intact
    /// on disk and is expanded into a bounded, read-only map on each launch.
    pub fn unpack(&self, bytes: &[u8]) -> Result<Files> {
        if bytes.len() > MAX_DOWNLOAD || digest(bytes) != self.sha256 {
            return Err("Bundle size or checksum mismatch".into());
        }
        let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())?;
        if zip.len() > MAX_FILES {
            return Err("Too many assets".into());
        }
        let mut files = Files::new();
        let mut left = MAX_EXPANDED;
        for i in 0..zip.len() {
            let file = zip.by_index(i).map_err(|e| e.to_string())?;
            let name = file.name().map_err(|e| e.to_string())?.into_owned();
            if name.len() > 512
                || name.contains(['\\', ':', '\0'])
                || name.split('/').any(|p| matches!(p, "" | "." | ".."))
                || !file.is_file()
                || file.is_symlink()
                || file.enclosed_name().is_none()
            {
                return Err("Unsafe bundle entry".into());
            }
            if file.size() > left as u64 {
                return Err("Bundle expands beyond limit".into());
            }
            let mut data = Vec::new();
            file.take(left as u64 + 1)
                .read_to_end(&mut data)
                .map_err(|e| e.to_string())?;
            left = left
                .checked_sub(data.len())
                .ok_or("Bundle expands beyond limit")?;
            if files.insert(format!("/{name}"), data).is_some() {
                return Err("Duplicate asset".into());
            }
        }
        let index = files.get("/index.html").ok_or("Missing index.html")?;
        if index.is_empty() || std::str::from_utf8(index).is_err() {
            return Err("Invalid index.html".into());
        }
        Ok(files)
    }
}

pub fn public_key(input: &str) -> Result<VerifyingKey> {
    let mut bytes = [0; 32];
    hex::decode_to_slice(input.trim(), &mut bytes).map_err(|e| e.to_string())?;
    VerifyingKey::from_bytes(&bytes).map_err(|e| e.to_string())
}

impl Manifest {
    pub fn verify(&self, key: &VerifyingKey) -> Result<()> {
        let signature = self
            .signature
            .parse::<Signature>()
            .map_err(|e| e.to_string())?;
        key.verify_strict(&self.fields.canonical()?, &signature)
            .map_err(|_| "Invalid release signature".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::Write;

    fn release(path: &str) -> (Manifest, Vec<u8>, VerifyingKey) {
        let key = SigningKey::from_bytes(&[17; 32]);
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file(path, zip::write::SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"<html></html>").unwrap();
        let bundle = zip.finish().unwrap().into_inner();
        let fields = Fields {
            ui_version: "1.1.0".parse().unwrap(),
            schema_version: 1,
            min_host_api: 1,
            notes: "Improved".into(),
            bundle_url: "https://example.org/ui.zip".into(),
            sha256: digest(&bundle),
        };
        let signature = hex::encode(key.sign(&fields.canonical().unwrap()).to_bytes());
        (Manifest { fields, signature }, bundle, key.verifying_key())
    }

    #[test]
    fn signature_covers_the_metadata() {
        let (mut release, _, key) = release("index.html");
        release.verify(&key).unwrap();
        release.fields.notes.push('!');
        assert!(release.verify(&key).is_err());
    }

    #[test]
    fn rejects_forged_signature_and_tampered_hash() {
        let (mut manifest, bytes, key) = release("index.html");
        let mut forged = manifest.clone();
        forged.signature = "00".repeat(64);
        assert!(forged.verify(&key).is_err());
        manifest.fields.sha256 = "00".repeat(32);
        assert!(manifest.verify(&key).is_err());
        assert!(manifest.fields.unpack(&bytes).is_err());
    }

    #[test]
    fn rejects_changed_archive() {
        let (release, mut bytes, _) = release("index.html");
        assert!(release.fields.unpack(&bytes).is_ok());
        bytes.push(1);
        assert!(release.fields.unpack(&bytes).is_err());
    }

    #[test]
    fn rejects_traversal_even_when_signed() {
        for path in [
            "../index.html",
            "/index.html",
            "a/../index.html",
            "x\\..\\index.html",
            "C:/index.html",
        ] {
            let (release, bytes, _) = release(path);
            assert_eq!(
                release.fields.unpack(&bytes).unwrap_err(),
                "Unsafe bundle entry"
            );
        }
    }

    #[test]
    fn schema_and_api_gate_updates() {
        let (release, _, _) = release("index.html");
        assert!(release.fields.compatible(1, 1));
        assert!(!release.fields.compatible(1, 2));
        assert!(!release.fields.compatible(0, 1));
    }
}
