use burnout_ota_tool::*;
use ed25519_dalek::{Signer, SigningKey};
use rand_core::OsRng;
use std::{
    env, fs,
    io::{Cursor, Write},
    path::Path,
};
use zip::{ZipWriter, write::SimpleFileOptions};

type Fallible<T> = std::result::Result<T, Box<dyn std::error::Error>>;

fn add_folder(root: &Path, dir: &Path, zip: &mut ZipWriter<Cursor<Vec<u8>>>) -> Fallible<()> {
    let mut entries = fs::read_dir(dir)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(|entry| entry.file_name());
    for entry in entries {
        let path = entry.path();
        let kind = entry.file_type()?;
        if kind.is_dir() {
            add_folder(root, &path, zip)?;
        } else if kind.is_file() {
            let name = path
                .strip_prefix(root)?
                .to_str()
                .ok_or("Non-UTF8 path")?
                .replace(std::path::MAIN_SEPARATOR, "/");
            zip.start_file(
                name,
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )?;
            std::io::copy(&mut fs::File::open(path)?, zip)?;
        } else {
            return Err("Only plain files and directories may be packed".into());
        }
    }
    Ok(())
}

fn main() -> Fallible<()> {
    let args: Vec<_> = env::args().skip(1).collect();
    match args.as_slice() {
        [cmd, secret] if cmd == "keygen" => {
            let key = SigningKey::generate(&mut OsRng);
            let mut opts = fs::OpenOptions::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                opts.mode(0o600);
            }
            let mut file = opts.write(true).create_new(true).open(secret)?;
            writeln!(file, "{}", hex::encode(key.to_bytes()))?;
            file.sync_all()?;
            println!("BURNOUT_OTA_PUBKEY={}", hex::encode(key.verifying_key().to_bytes()));
        }
        [cmd, secret, dist, out, version, api, schema, url, notes] if cmd == "pack" => {
            let root = Path::new(dist).canonicalize()?;
            let key_path = Path::new(secret).canonicalize()?;
            let out = Path::new(out);
            fs::create_dir_all(out)?;
            if key_path.starts_with(&root) || out.canonicalize()?.starts_with(&root) {
                return Err("Keep keys and output outside the UI directory".into());
            }
            let mut seed = [0; 32];
            hex::decode_to_slice(fs::read_to_string(key_path)?.trim(), &mut seed)?;
            let key = SigningKey::from_bytes(&seed);
            let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
            add_folder(&root, &root, &mut zip)?;
            let bytes = zip.finish()?.into_inner();
            let fields = Fields { ui_version: version.parse()?, min_host_api: api.parse()?,
                schema_version: schema.parse()?, notes: notes.clone(), bundle_url: url.clone(), sha256: digest(&bytes) };
            fields.unpack(&bytes)?;
            let signature = hex::encode(key.sign(&fields.canonical()?).to_bytes());
            let manifest = serde_json::to_vec_pretty(&Manifest { fields, signature })?;
            if manifest.len() > MAX_MANIFEST { return Err("Manifest too large".into()); }
            fs::write(out.join("bundle.zip"), bytes)?;
            fs::write(out.join("manifest.json"), manifest)?;
        }
        _ => return Err("Usage: burnout-ota-tool keygen PRIVATE_FILE\n       burnout-ota-tool pack PRIVATE_FILE DIST OUT UI_VERSION MIN_HOST_API SCHEMA_VERSION HTTPS_BUNDLE_URL NOTES".into())
    }
    Ok(())
}
