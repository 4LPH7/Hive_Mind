//! Always: record the git commit for `hive --version` (HIVE_GIT_SHA), and on Windows give the program its icon, its version
//! and its manifest.
//! Feature `semantic` only: fetch a pinned model2vec model once, verify it, shrink it and hand it to
//! `include_bytes!` (ADR 0010). Downloads are cached under `<target dir>/model-cache`, so rebuilds are offline.

fn main() {
    git_sha();
    windows::build();
    // Without the feature the model step does nothing (and needs no network).
    #[cfg(feature = "semantic")]
    model::build();
}

/// `HIVE_GIT_SHA` for `hive --version`: short HEAD, `-dirty` when tracked files differ, `unknown` without git
/// (e.g. a crates.io build). Repo-selecting git variables are cleared so a caller's GIT_DIR cannot change the
/// answer. Reruns when HEAD, the branch ref, the index or the sources change.
fn git_sha() {
    use std::process::Command;
    let git = |args: &[&str]| {
        let mut c = Command::new("git");
        c.args(args);
        for v in [
            "GIT_DIR",
            "GIT_WORK_TREE",
            "GIT_COMMON_DIR",
            "GIT_OBJECT_DIRECTORY",
            "GIT_ALTERNATE_OBJECT_DIRECTORIES",
            "GIT_INDEX_FILE",
        ] {
            c.env_remove(v);
        }
        c.output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
    };
    for p in ["build.rs", "Cargo.toml", "src"] {
        println!("cargo:rerun-if-changed={p}");
    }
    // worktrees keep HEAD and the index under a per-worktree git dir, refs under the common dir
    for path in ["HEAD", "index"] {
        if let Some(p) = git(&["rev-parse", "--git-path", path]) {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    if let Some(r) = git(&["symbolic-ref", "-q", "HEAD"]) {
        if let Some(p) = git(&["rev-parse", "--git-path", &r]) {
            println!("cargo:rerun-if-changed={p}");
        }
    }
    let sha = match git(&["rev-parse", "--short=8", "HEAD"]) {
        Some(s) if !s.is_empty() => {
            let dirty = git(&["status", "--porcelain", "--untracked-files=no"])
                .is_some_and(|o| !o.is_empty());
            if dirty {
                format!("{s}-dirty")
            } else {
                s
            }
        }
        _ => "unknown".to_string(),
    };
    println!("cargo:rustc-env=HIVE_GIT_SHA={sha}");
}

/// Writes a resource file (.res), which Microsoft's linker takes as it is. So no other tool and no crate is needed.
mod windows {
    use std::{env, fs, path::PathBuf};

    const ICON: u16 = 3;
    const GROUP_ICON: u16 = 14;
    const VERSION: u16 = 16;
    const MANIFEST: u16 = 24;

    pub fn build() {
        let target = |key: &str| env::var(format!("CARGO_CFG_TARGET_{key}")).unwrap_or_default();
        if target("OS") != "windows" || target("ENV") != "msvc" {
            return;
        }
        let read = |name: &str| {
            println!("cargo:rerun-if-changed={name}");
            fs::read(name).unwrap_or_else(|e| panic!("{name}: {e}"))
        };
        let icon = read("assets/app/hive.ico");
        let mut out = Vec::new();
        add(&mut out, 0, 0, &[]); // marks the file as one for 32 and 64 bit
        let count = u16::from_le_bytes([icon[4], icon[5]]);
        let mut group = icon[..6].to_vec();
        for id in 1..=count {
            let entry = &icon[6 + 16 * (id as usize - 1)..][..16];
            let number =
                |at: usize| u32::from_le_bytes(entry[at..at + 4].try_into().unwrap()) as usize;
            add(&mut out, ICON, id, &icon[number(12)..][..number(8)]);
            group.extend(&entry[..12]);
            group.extend(id.to_le_bytes());
        }
        add(&mut out, GROUP_ICON, 1, &group);
        add(&mut out, VERSION, 1, &version());
        add(&mut out, MANIFEST, 1, &read("assets/app/hive.manifest"));
        let file = PathBuf::from(env::var("OUT_DIR").unwrap()).join("hive.res");
        fs::write(&file, out).unwrap();
        println!("cargo:rustc-link-arg-bins={}", file.display());
        // libraries come from System32 only, never from the folder that hive.exe was downloaded to
        println!("cargo:rustc-link-arg-bins=/DEPENDENTLOADFLAG:0x800");
    }

    fn pad(out: &mut Vec<u8>) {
        while !out.len().is_multiple_of(4) {
            out.push(0);
        }
    }

    fn add(out: &mut Vec<u8>, kind: u16, id: u16, data: &[u8]) {
        pad(out);
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(32u32.to_le_bytes()); // this head
        for word in [
            0xffff,
            kind,
            0xffff,
            id,
            0,
            0,
            0,
            if data.is_empty() { 0 } else { 0x0409 },
        ] {
            out.extend(word.to_le_bytes());
        }
        out.extend([0; 8]);
        out.extend(data);
    }

    /// One block of a version resource: its length, its value and what is in it.
    fn block(name: &str, text: bool, value: &[u8], inner: &[Vec<u8>]) -> Vec<u8> {
        let units = if text { value.len() / 2 } else { value.len() };
        let mut out = vec![0, 0];
        out.extend((units as u16).to_le_bytes());
        out.extend((text as u16).to_le_bytes());
        out.extend(wide(name));
        pad(&mut out);
        out.extend(value);
        for part in inner {
            pad(&mut out);
            out.extend(part);
        }
        let length = out.len() as u16;
        out[..2].copy_from_slice(&length.to_le_bytes());
        out
    }

    fn wide(text: &str) -> Vec<u8> {
        let units = text.encode_utf16().chain([0]);
        units.flat_map(u16::to_le_bytes).collect()
    }

    /// What Explorer and the Task Manager show about the program.
    fn version() -> Vec<u8> {
        let part = |key: &str| {
            env::var(format!("CARGO_PKG_VERSION_{key}"))
                .unwrap()
                .parse::<u32>()
                .unwrap()
        };
        let (high, low) = (part("MAJOR") << 16 | part("MINOR"), part("PATCH") << 16);
        let fixed = [
            0xfeef04bd, 0x10000, high, low, high, low, 0x3f, 0, 0x40004, 1, 0, 0, 0,
        ];
        let fixed: Vec<u8> = fixed.iter().flat_map(|n: &u32| n.to_le_bytes()).collect();
        let number = env::var("CARGO_PKG_VERSION").unwrap();
        let said = [
            ("FileDescription", "Hive Mind"),
            ("ProductName", "Hive Mind"),
            ("FileVersion", &number),
            ("ProductVersion", &number),
            ("OriginalFilename", "hive.exe"),
            ("LegalCopyright", "4LPH7, BUSL-1.1"),
        ];
        let said = said.map(|(key, text)| block(key, true, &wide(text), &[]));
        let table = block("040904B0", true, &[], &said);
        let language = block("Translation", false, &[0x09, 0x04, 0xb0, 0x04], &[]);
        let parts = [
            block("StringFileInfo", true, &[], &[table]),
            block("VarFileInfo", true, &[], &[language]),
        ];
        block("VS_VERSION_INFO", false, &fixed, &parts)
    }
}

#[cfg(feature = "semantic")]
mod model {
    use sha2::{Digest, Sha256};
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// f16 tables above this size are stored as int8 with one scale per row instead.
    const MAX_F16_BYTES: usize = 40 * 1024 * 1024;
    /// Bump when `shrink` changes its output, so a cached OUT_DIR copy is rebuilt.
    const SHRINK_VERSION: u32 = 1;

    struct Pin {
        name: &'static str,
        rev: &'static str,
        /// (file, sha256) for every file embedded.
        files: [(&'static str, &'static str); 3],
    }

    const PINS: &[Pin] = &[
        Pin {
            name: "potion-retrieval-32M",
            rev: "6fc8051fab2a1e0ee76689cf08c853792ac285e7",
            files: [
                (
                    "model.safetensors",
                    "07609e5bd33aad37900b3fd62f4ec96f6daec88ca4d46b9d8b928bfababf6ea0",
                ),
                (
                    "tokenizer.json",
                    "7d75cbc54318138807c401b0f0c9721117c628b39de8e8e0edb6cb17e0ee7d18",
                ),
                (
                    "config.json",
                    "63c00d90824c832c04ec1d02b6a983fb90489bf049f29fbff15ba481b8a432ee",
                ),
            ],
        },
        Pin {
            name: "potion-base-8M",
            rev: "bf8b056651a2c21b8d2565580b8569da283cab23",
            files: [
                (
                    "model.safetensors",
                    "f65d0f325faadc1e121c319e2faa41170d3fa07d8c89abd48ca5358d9a223de2",
                ),
                (
                    "tokenizer.json",
                    "e67e803f624fb4d67dea1c730d06e1067e1b14d830e2c2202569e3ef0f70bb50",
                ),
                (
                    "config.json",
                    "2a6ac0e9aaa356a68a5688070db78fc3a464fefe85d2f06a1905ce3718687553",
                ),
            ],
        },
    ];

    /// The model compiled in unless HIVE_SEMANTIC_MODEL names another pinned one. ADR 0010's rule picked the
    /// 8M model: its held-out nDCG@5 (0.647) was within 0.02 of potion-retrieval-32M (0.631).
    const DEFAULT_MODEL: &str = "potion-base-8M";

    fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect()
    }

    /// Cached file, downloaded on first use and checked against its pinned hash every build.
    fn fetch(pin: &Pin, cache: &Path, file: &str, want: &str) -> Vec<u8> {
        let path = cache.join(file);
        if !path.exists() {
            let url = format!(
                "https://huggingface.co/minishlab/{}/resolve/{}/{file}",
                pin.name, pin.rev
            );
            let part = cache.join(format!("{file}.part"));
            let ok = Command::new("curl")
                .args(["-sfL", "--retry", "3", "-o"])
                .arg(&part)
                .arg(&url)
                .status()
                .map(|s| s.success())
                .unwrap_or(false);
            if !ok {
                panic!("semantic: download failed: {url} (needs curl and network once; cached afterwards in {})", cache.display());
            }
            fs::rename(&part, &path).expect("semantic: cannot move download into the cache");
        }
        let bytes = fs::read(&path).expect("semantic: cannot read cached model file");
        let got = sha256_hex(&bytes);
        if got != want {
            let _ = fs::remove_file(&path);
            panic!(
                "semantic: sha256 mismatch for {}/{file} at {}: expected {want}, got {got}. The cached copy was deleted; \
                 if the pin is right, rebuild to download again.",
                pin.name, pin.rev
            );
        }
        bytes
    }

    /// (rows, cols, f32 values) of the single `embeddings` tensor of a model2vec safetensors file.
    fn read_embeddings(bytes: &[u8]) -> (usize, usize, Vec<f32>) {
        let hlen = u64::from_le_bytes(bytes[..8].try_into().unwrap()) as usize;
        let header: serde_json::Value =
            serde_json::from_slice(&bytes[8..8 + hlen]).expect("semantic: bad safetensors header");
        let tensors: Vec<&String> = header
            .as_object()
            .unwrap()
            .keys()
            .filter(|k| *k != "__metadata__")
            .collect();
        assert!(
            tensors == ["embeddings"],
            "semantic: expected only an `embeddings` tensor, found {tensors:?}"
        );
        let t = &header["embeddings"];
        assert_eq!(t["dtype"], "F32", "semantic: embeddings must be F32");
        let shape: Vec<usize> = t["shape"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as usize)
            .collect();
        let off: Vec<usize> = t["data_offsets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as usize)
            .collect();
        let data = &bytes[8 + hlen + off[0]..8 + hlen + off[1]];
        let vals: Vec<f32> = data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&c| f32::from_le_bytes(c))
            .collect();
        assert_eq!(vals.len(), shape[0] * shape[1]);
        (shape[0], shape[1], vals)
    }

    /// A safetensors file holding `tensors` as (name, dtype, shape, raw bytes), in order.
    fn write_safetensors(tensors: &[(&str, &str, Vec<usize>, Vec<u8>)]) -> Vec<u8> {
        let mut header = serde_json::Map::new();
        let mut at = 0usize;
        for (name, dtype, shape, raw) in tensors {
            header.insert(
                name.to_string(),
                serde_json::json!({"dtype": dtype, "shape": shape, "data_offsets": [at, at + raw.len()]}),
            );
            at += raw.len();
        }
        let mut h = serde_json::to_vec(&header).unwrap();
        while !h.len().is_multiple_of(8) {
            h.push(b' ');
        }
        let mut out = (h.len() as u64).to_le_bytes().to_vec();
        out.extend(h);
        for (_, _, _, raw) in tensors {
            out.extend(raw);
        }
        out
    }

    fn cosine(a: &[f32], b: &[f32]) -> f32 {
        let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
        let na: f32 = a.iter().map(|x| x * x).sum::<f32>().sqrt();
        let nb: f32 = b.iter().map(|x| x * x).sum::<f32>().sqrt();
        dot / (na * nb).max(1e-12)
    }

    /// Shrink to f16, or to int8 rows with a per-row scale (stored as model2vec token `weights`) when f16 is too big.
    /// Asserts that mean-pooled sentences keep cosine >= 0.99 to the f32 original.
    fn shrink(rows: usize, cols: usize, vals: &[f32]) -> (Vec<u8>, &'static str) {
        let (restored, out, kind) = if rows * cols * 2 <= MAX_F16_BYTES {
            let halves: Vec<half::f16> = vals.iter().map(|&v| half::f16::from_f32(v)).collect();
            let raw: Vec<u8> = halves.iter().flat_map(|h| h.to_le_bytes()).collect();
            let restored: Vec<f32> = halves.iter().map(|h| h.to_f32()).collect();
            let st = write_safetensors(&[("embeddings", "F16", vec![rows, cols], raw)]);
            (restored, st, "f16")
        } else {
            let mut q = Vec::with_capacity(vals.len());
            let mut scales = Vec::with_capacity(rows);
            let mut restored = Vec::with_capacity(vals.len());
            for row in vals.chunks_exact(cols) {
                let max = row.iter().fold(0f32, |m, v| m.max(v.abs()));
                let s = if max > 0.0 { max / 127.0 } else { 1.0 };
                for &v in row {
                    let x = (v / s).round().clamp(-127.0, 127.0) as i8;
                    q.push(x as u8);
                    restored.push(x as f32 * s);
                }
                scales.push(s);
            }
            let w: Vec<u8> = scales.iter().flat_map(|s| s.to_le_bytes()).collect();
            let st = write_safetensors(&[
                ("embeddings", "I8", vec![rows, cols], q),
                ("weights", "F32", vec![rows], w),
            ]);
            (restored, st, "int8")
        };
        // Pooled "sentences" of 8 consecutive tokens, spread over the vocabulary.
        for start in (1000..rows.saturating_sub(8)).step_by(rows / 16 + 1) {
            let pool = |t: &[f32]| -> Vec<f32> {
                let mut s = vec![0f32; cols];
                for r in start..start + 8 {
                    for (a, b) in s.iter_mut().zip(&t[r * cols..(r + 1) * cols]) {
                        *a += b;
                    }
                }
                s
            };
            let c = cosine(&pool(vals), &pool(&restored));
            assert!(
                c >= 0.99,
                "semantic: {kind} pooled cosine {c} < 0.99 at row {start}"
            );
        }
        (out, kind)
    }

    pub fn build() {
        println!("cargo:rerun-if-changed=build.rs");
        println!("cargo:rerun-if-env-changed=HIVE_SEMANTIC_MODEL");
        let name =
            std::env::var("HIVE_SEMANTIC_MODEL").unwrap_or_else(|_| DEFAULT_MODEL.to_string());
        let pin = PINS.iter().find(|p| p.name == name).unwrap_or_else(|| {
            panic!("semantic: HIVE_SEMANTIC_MODEL={name} is not pinned in build.rs")
        });
        let out = PathBuf::from(std::env::var("OUT_DIR").unwrap());
        // The real target dir: CARGO_TARGET_DIR, else OUT_DIR = <target>[/<triple>]/<profile>/build/<pkg>/out.
        let target = std::env::var_os("CARGO_TARGET_DIR")
            .map(PathBuf::from)
            .unwrap_or_else(|| out.ancestors().nth(4).unwrap().to_path_buf());
        let cache = target
            .join("model-cache")
            .join(format!("{}-{}", pin.name, pin.rev));
        fs::create_dir_all(&cache).expect("semantic: cannot create the model cache");

        let [(_, model_sha), (_, tok_sha), (_, cfg_sha)] = pin.files;
        let model = fetch(pin, &cache, "model.safetensors", model_sha);
        let tokenizer = fetch(pin, &cache, "tokenizer.json", tok_sha);
        let config = fetch(pin, &cache, "config.json", cfg_sha);

        let shrunk = out.join("model.safetensors");
        let stamp = out.join("model.stamp");
        let want_stamp = format!("{}@{} shrink v{SHRINK_VERSION}", pin.name, pin.rev);
        if fs::read_to_string(&stamp).ok().as_deref() != Some(want_stamp.as_str())
            || !shrunk.exists()
        {
            let (rows, cols, vals) = read_embeddings(&model);
            let (bytes, kind) = shrink(rows, cols, &vals);
            fs::write(&shrunk, bytes).unwrap();
            fs::write(&stamp, &want_stamp).unwrap();
            println!(
                "cargo:warning=semantic: embedded {} ({rows}x{cols}, {kind})",
                pin.name
            );
        }
        fs::write(out.join("tokenizer.json"), tokenizer).unwrap();
        fs::write(out.join("config.json"), config).unwrap();
        println!(
            "cargo:rustc-env=HIVE_SEMANTIC_MODEL_ID={}@{}",
            pin.name,
            &pin.rev[..7]
        );
    }
}
